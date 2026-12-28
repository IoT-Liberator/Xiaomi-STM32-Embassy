//! What the selected display of the Elite, 4, 4 Pro and Smartmi gets, and what the host link and
//! the sensors make of it.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod product;

use display_core::Interface;
use embassy_futures::block_on;
use link_service::{LINE_OUT, Snapshot};
use product::{panel, settings};
use purifier_core::{FilterLife, Request};
use purifier_profiles::wire::{MB5, MEB1, VB4, ZA1};
use purifier_ui::panel::{Effect, ProductPanel, status};
use purifier_ui::{NetUi, Note, Overlay, SecondaryReading, screens::ModeView};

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

#[test]
fn each_panel_starts_with_its_own_commands_and_one_visible_frame() {
    for (product, startup, columns, rows) in [
        (&MEB1, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&MB5, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&VB4, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&ZA1, 25, [0x21, 16, 79], [0x22, 0, 95]),
    ] {
        let mut bus = Bus::default();
        let mut panel = panel(product);
        let mut output = purifier_ui::panel::PanelOutput::new(panel.ui().profile());
        let mut st = status(settings());
        st.pm25 = Some(37);
        block_on(output.tick(0, panel.snapshot(st), &mut bus)).unwrap();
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
        let expected = frame.clone();
        let before = packets.len();
        block_on(output.tick(100, panel.snapshot(st), &mut bus)).unwrap();
        assert_eq!(before, bus.packets.len());
        st.powered = false;
        block_on(output.tick(200, panel.snapshot(st), &mut bus)).unwrap();
        assert_eq!(bus.packets.last(), Some(&(false, vec![0xae])));
        st.powered = true;
        block_on(output.tick(300, panel.snapshot(st), &mut bus)).unwrap();
        assert_eq!(bus.packets[before + 3], (true, expected));
    }
}

#[test]
fn a_failed_display_is_started_again_after_a_second() {
    for product in [&MEB1, &MB5, &VB4, &ZA1] {
        let mut panel = panel(product);
        let mut output = purifier_ui::panel::PanelOutput::new(panel.ui().profile());
        let st = status(settings());
        let mut bus = Bus {
            fail: true,
            ..Bus::default()
        };
        assert!(block_on(output.tick(0, panel.snapshot(st), &mut bus)).is_err());
        let mut recovered = Bus::default();
        block_on(output.tick(999, panel.snapshot(st), &mut recovered)).unwrap();
        assert!(recovered.packets.is_empty());
        block_on(output.tick(1000, panel.snapshot(st), &mut recovered)).unwrap();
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
fn disconnecting_the_host_clears_the_code_and_stops_identify() {
    for product in [&MEB1, &MB5, &VB4, &ZA1] {
        let mut panel = panel(product);
        let (mut link, mut ctl) = product::session(product, settings());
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

#[test]
fn power_on_at_the_unit_shows_the_filter_once_and_the_network_does_not() {
    let (mut link, mut ctl) = product::session(&VB4, settings());
    let mut panel = panel(&VB4);
    let known = Snapshot {
        filter: Some(FilterLife {
            life_pct: 79,
            used_hours: 1517,
        }),
        ..Snapshot::default()
    };
    let filter = Some(Overlay::Note(Note::FilterLife(79)));
    let mut step = |now, panel: &mut ProductPanel, settings, snap: &Snapshot| {
        panel.status_from_link(now, &mut link, settings, snap);
        panel.ui().overlay(now)
    };
    // At start, as soon as the tag has been read.
    assert_eq!(
        step(0, &mut panel, ctl.settings(), &Snapshot::default()),
        None
    );
    assert_eq!(step(100, &mut panel, ctl.settings(), &known), filter);
    assert_eq!(step(4_000, &mut panel, ctl.settings(), &known), None);
    // Off and on over the network.
    for (now, on) in [(5_000, false), (6_000, true)] {
        ctl.apply(Request::SetPower(on)).unwrap();
        assert_eq!(step(now, &mut panel, ctl.settings(), &known), None);
    }
    // Off and on with the key.
    let (mut other, _) = product::session(&VB4, settings());
    for (now, on, shown) in [(7_000, false, None), (8_000, true, filter)] {
        ctl.apply(Request::SetPower(on)).unwrap();
        panel.feedback(now, Effect::SetPower(on), &mut other);
        assert_eq!(step(now, &mut panel, ctl.settings(), &known), shown);
    }
}

#[test]
fn the_status_has_the_functions_the_second_reading_and_the_grille() {
    use SecondaryReading::{Coarse, Pm10, Tvoc};
    for (product, coarse, gas, pm10, expected) in [
        (&MEB1, Some(30), None, Some(34), Some(Coarse(30))),
        (&MB5, None, None, Some(34), Some(Pm10(34))),
        (&VB4, Some(30), None, None, Some(Coarse(30))),
        (&VB4, None, None, Some(0), Some(Pm10(0))),
        (&VB4, None, None, None, None),
        (&ZA1, Some(39), Some(61), None, Some(Coarse(39))),
        (&ZA1, None, Some(61), Some(35), Some(Tvoc(61))),
        (&ZA1, None, None, Some(35), Some(Pm10(35))),
    ] {
        let (mut link, ctl) = product::session(product, settings());
        link.model_state.coarse = coarse;
        link.model_state.gas = gas;
        link.model_state.grille_open = true;
        (
            link.model_state.ionizer,
            link.model_state.plasma.on,
            link.model_state.uv,
        ) = (true, true, true);
        let snapshot = Snapshot {
            display_pm10: pm10,
            ..Snapshot::default()
        };
        let st = panel(product).status_from_link(0, &mut link, ctl.settings(), &snapshot);
        assert_eq!(st.secondary, expected);
        assert!(st.cover_open && !st.door_open);
        let (elite, four) = (
            product.wire.model == "zhimi.airp.meb1",
            product.wire.model.ends_with("b5") || product.wire.model.ends_with("vb4"),
        );
        assert_eq!(
            (st.functions.ionizer, st.functions.plasma, st.functions.uv),
            (four, elite, elite)
        );
    }
}
