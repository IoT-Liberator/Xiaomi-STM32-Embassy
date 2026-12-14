//! Exercise the selected controller, shared renderer and real host-link parser.
#![cfg(feature = "products")]
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use display_core::Interface;
use embassy_futures::block_on;
use link_service::{Front, Identity, LINE_OUT, Snapshot};
use panel_service::{ProductPanel, status};
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::{MB5, MEB1, VB4, ZA1};
use purifier_ui::{NetUi, screens::ModeView};

#[derive(Default)]
struct Bus {
    // true for a data transfer, false for a command
    packets: Vec<(bool, Vec<u8>)>,
    fail: bool,
}
impl Interface for Bus {
    type Error = ();
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.packets.push((false, bytes.to_vec()));
        Ok(())
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        if self.fail {
            return Err(());
        }
        self.packets.push((true, bytes.to_vec()));
        Ok(())
    }
}

fn settings() -> Settings {
    Settings {
        power: true,
        mode: Mode::Auto,
        favorite_level: 0,
        fan_level: 1,
        brightness: 2,
        buzzer: true,
        child_lock: false,
    }
}

#[test]
fn one_renderer_selects_the_right_commands_and_one_visible_frame() {
    let mut expected = None;
    for (product, startup, columns, rows) in [
        (&MEB1, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&MB5, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&VB4, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&ZA1, 25, [0x21, 16, 79], [0x22, 0, 95]),
    ] {
        let mut bus = Bus::default();
        let mut panel = ProductPanel::new(product);
        let mut st = status(settings());
        st.pm25 = Some(37);
        block_on(panel.tick(0, &st, &mut bus)).unwrap();
        let packets = &bus.packets;
        if startup == 25 {
            assert_eq!(
                packets[..25]
                    .iter()
                    .filter(|(data, _)| !data)
                    .map(|(_, b)| b.len())
                    .sum::<usize>(),
                45
            );
            assert_eq!(packets[23], (true, vec![0; 6144]));
            assert_eq!(packets[24], (false, vec![0xaf]));
            assert_eq!(
                panel.ui().profile().next_mode(ModeView::Sleep),
                ModeView::Favorite(0)
            );
        } else {
            assert_eq!(
                packets[5].1[0],
                if product.wire.model == "zhimi.airp.meb1" {
                    0xa2
                } else {
                    0xa0
                }
            );
            assert_eq!(packets[17], (false, vec![0xcb]));
            assert_eq!(
                panel.ui().profile().next_mode(ModeView::Sleep),
                ModeView::Level(1)
            );
        }
        assert_eq!(packets[startup], (false, columns.to_vec()));
        assert_eq!(packets[startup + 1], (false, rows.to_vec()));
        let (data, frame) = &packets[startup + 2];
        assert!(*data && frame.len() == 6144 && frame.iter().any(|b| *b != 0));
        assert_eq!(frame, expected.get_or_insert_with(|| frame.clone()));
        let before = packets.len();
        block_on(panel.tick(100, &st, &mut bus)).unwrap();
        assert_eq!(before, bus.packets.len());
        st.powered = false;
        block_on(panel.tick(200, &st, &mut bus)).unwrap();
        assert_eq!(bus.packets.last(), Some(&(false, vec![0xae])));
        st.powered = true;
        block_on(panel.tick(300, &st, &mut bus)).unwrap();
        assert_eq!(bus.packets[before + 3], (true, expected.clone().unwrap()));
    }
}

#[test]
fn failure_reinitializes_the_selected_driver_with_a_new_borrow() {
    for product in [&MEB1, &MB5, &VB4, &ZA1] {
        let mut panel = ProductPanel::new(product);
        let st = status(settings());
        let mut bus = Bus {
            fail: true,
            ..Bus::default()
        };
        assert!(block_on(panel.tick(0, &st, &mut bus)).is_err());
        let mut recovered = Bus::default();
        block_on(panel.tick(999, &st, &mut recovered)).unwrap();
        assert!(recovered.packets.is_empty());
        block_on(panel.tick(1000, &st, &mut recovered)).unwrap();
        assert_eq!(recovered.packets[0], bus.packets[0]);
        assert!(
            recovered
                .packets
                .iter()
                .any(|(d, p)| *d && p.len() == 6144 && p.iter().any(|x| *x != 0))
        );
    }
}

#[test]
fn host_notifications_reach_the_screen_and_disconnect_clears_the_code() {
    for product in [&MEB1, &MB5, &VB4, &ZA1] {
        let mut panel = ProductPanel::new(product);
        let (mut link, mut ctl) =
            Front::for_product(Identity::default(), 0, settings(), product).unwrap();
        let mut output = [0; LINE_OUT];
        let snap = Snapshot {
            temp: Some(224),
            rh: Some(556),
            pm25: Some(18),
            ..Snapshot::default()
        };
        let mut now = 0;
        for (command, shows, window, chirp) in [
            ("down get_properties 91 1", false, false, false),
            ("down set_properties 91 20 \"20\"", false, true, false),
            (
                "down set_properties 91 20 \"30,00000000000,TEST\"",
                true,
                false,
                false,
            ),
            ("down set_properties 91 21 10", true, false, true),
        ] {
            loop {
                let sent = link
                    .poll_tx(now, ctl.settings(), snap, &mut output)
                    .unwrap();
                if sent == b"get_down\r" {
                    break;
                }
                link.on_bytes(now, b"ok\r", &mut ctl);
            }
            link.on_bytes(now, format!("{command}\r").as_bytes(), &mut ctl);
            let result = link
                .poll_tx(now, ctl.settings(), snap, &mut output)
                .unwrap();
            assert!(result.starts_with(b"result 91 "));
            link.on_bytes(now, b"ok\r", &mut ctl);
            let st = panel.status_from_link(now, &mut link, ctl.settings(), &snap);
            assert!(st.matter);
            assert_eq!(st.net, NetUi::Unknown);
            assert_eq!((st.temp, st.rh, st.pm25), (Some(22), Some(56), Some(18)));
            assert_eq!(panel.ui().qr_shown(now), shows);
            assert_eq!(panel.ui().window_left(now).is_some(), window);
            assert_eq!(panel.take_chirp(), chirp);
            assert!(!panel.take_chirp());
            now += 200;
        }
        assert!(panel.ui().identifying(now));
        now += 3000;
        let _ = link.poll_tx(now, ctl.settings(), snap, &mut output);
        let st = panel.status_from_link(now, &mut link, ctl.settings(), &snap);
        assert!(!st.matter);
        assert!(!panel.ui().qr_shown(now));
        assert!(!panel.ui().identifying(now));
    }
}
