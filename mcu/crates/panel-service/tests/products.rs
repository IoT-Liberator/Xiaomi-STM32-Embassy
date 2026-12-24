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

use panel_service::{Controls, Effect};
use purifier_core::{FilterLife, Request};
use purifier_ui::{Note, Overlay};

#[test]
fn elite_taps_use_four_separate_channels_and_a_three_state_brightness() {
    let (_, mut ctl) = Front::for_product(Identity::default(), 0, settings(), &MEB1).unwrap();
    let mut keys = Controls::new(&MEB1);
    // Ignore a key held across startup.
    assert_eq!(keys.sample(0, 1, &mut ctl), None);
    assert_eq!(keys.sample(100, 0, &mut ctl), None);
    assert!(ctl.settings().power);
    for (down, key, ms, expected) in [
        (200, 2, 20, None),
        (300, 2, 21, Some(Effect::NextMode)),
        (400, 2, 500, None),
        (1000, 4, 499, Some(Effect::Plasma)),
        (1600, 8, 90, Some(Effect::NextBrightness)),
        (1800, 1, 80, Some(Effect::SetPower(false))),
    ] {
        assert_eq!(keys.sample(down, key, &mut ctl), None);
        assert_eq!(keys.sample(down + ms, 0, &mut ctl), expected);
    }
    assert!(keys.take_plasma_toggle());
    assert!(!keys.take_plasma_toggle());
    assert_eq!(ctl.settings().mode, Mode::Sleep);
    assert_eq!(ctl.settings().brightness, 1);
    assert!(!ctl.settings().power);
    assert_eq!(keys.gesture(true, Some(3), &mut ctl), None);
}

#[test]
fn fourth_generation_power_mode_and_display_are_independent() {
    for product in [&MB5, &VB4] {
        let (_, mut ctl) = Front::for_product(Identity::default(), 0, settings(), product).unwrap();
        let mut keys = Controls::new(product);
        keys.sample(0, 0, &mut ctl);
        for (down, mask, expected) in [
            (100, 1, Effect::SetPower(false)),
            (200, 1, Effect::SetPower(true)),
            (300, 2, Effect::NextMode),
            (400, 2, Effect::NextMode),
            (500, 4, Effect::NextBrightness),
        ] {
            assert_eq!(keys.sample(down, mask, &mut ctl), None);
            assert_eq!(keys.sample(down + 30, 0, &mut ctl), Some(expected));
        }
        let st = ctl.settings();
        assert_eq!((st.mode, st.fan_level, st.brightness), (Mode::Manual, 1, 1));
        assert_eq!(keys.sample(550, 3, &mut ctl), None);
        assert_eq!(keys.sample(600, 2, &mut ctl), None);
        assert_eq!(keys.sample(700, 0, &mut ctl), None);
        assert_eq!(ctl.settings(), st);
        assert!(!keys.take_plasma_toggle());
    }
}

#[test]
fn a_long_press_changes_the_lock_once_and_locked_taps_leave_settings_alone() {
    for (product, duration) in [(&MEB1, 7001), (&MB5, 7000), (&VB4, 7000)] {
        let (_, mut ctl) = Front::for_product(Identity::default(), 0, settings(), product).unwrap();
        let mut keys = Controls::new(product);
        keys.sample(0, 0, &mut ctl);
        keys.sample(100, 2, &mut ctl);
        assert_eq!(keys.sample(99 + duration, 2, &mut ctl), None);
        assert_eq!(
            keys.sample(100 + duration, 2, &mut ctl),
            Some(Effect::ChildLock(true))
        );
        assert_eq!(keys.sample(101 + duration, 0, &mut ctl), None);
        let before = ctl.settings();
        keys.sample(8000, 1, &mut ctl);
        assert_eq!(keys.sample(8100, 0, &mut ctl), Some(Effect::LockedTouch));
        assert_eq!(before, ctl.settings());
        keys.sample(9000, 2, &mut ctl);
        assert_eq!(
            keys.sample(9000 + duration, 0, &mut ctl),
            Some(Effect::ChildLock(false))
        );
        assert_eq!(ctl.settings(), settings());
    }
}

#[test]
fn smartmi_keys_advance_without_manual_and_off_is_a_two_second_hold() {
    let (_, mut ctl) = Front::for_product(Identity::default(), 0, settings(), &ZA1).unwrap();
    let mut keys = Controls::new(&ZA1);
    keys.sample(0, 0, &mut ctl);
    for (start, mode) in [(50, Mode::Sleep), (150, Mode::Favorite), (250, Mode::Auto)] {
        keys.sample(start, 1, &mut ctl);
        assert_eq!(keys.sample(start + 50, 0, &mut ctl), Some(Effect::NextMode));
        assert_eq!(ctl.settings().mode, mode);
    }
    keys.sample(400, 2, &mut ctl);
    assert_eq!(keys.sample(450, 0, &mut ctl), Some(Effect::NextBrightness));
    keys.sample(500, 1, &mut ctl);
    assert_eq!(keys.sample(2499, 1, &mut ctl), None);
    assert_eq!(
        keys.sample(2500, 1, &mut ctl),
        Some(Effect::SetPower(false))
    );
    assert_eq!(keys.sample(2600, 0, &mut ctl), None);
    assert_eq!(keys.gesture(true, Some(3), &mut ctl), None);
    keys.sample(2700, 1, &mut ctl);
    assert_eq!(keys.sample(2750, 0, &mut ctl), Some(Effect::SetPower(true)));
}

#[test]
fn smartmi_gestures_change_pages_cycle_both_ways_and_stop_only_on_the_eighth() {
    let (mut link, mut ctl) = Front::for_product(Identity::default(), 0, settings(), &ZA1).unwrap();
    let mut keys = Controls::new(&ZA1);
    let mut panel = ProductPanel::new(&ZA1);
    let snap = Snapshot {
        filter: Some(FilterLife {
            life_pct: 60,
            used_hours: 5,
        }),
        ..Snapshot::default()
    };
    for (id, overlay) in [(2, Some(Overlay::Note(Note::FilterLife(60)))), (1, None)] {
        let effect = keys.gesture(true, Some(id), &mut ctl).unwrap();
        panel.feedback(100, effect, &mut link);
        panel.status_from_link(100, &mut link, ctl.settings(), &snap);
        assert_eq!(panel.ui().overlay(100), overlay);
        assert_eq!(ctl.settings(), settings());
    }
    for (id, mode) in [
        (4, Mode::Favorite),
        (3, Mode::Auto),
        (3, Mode::Sleep),
        (4, Mode::Auto),
    ] {
        assert_eq!(
            keys.gesture(true, Some(id), &mut ctl),
            Some(Effect::NextMode)
        );
        assert_eq!(ctl.settings().mode, mode);
    }
    ctl.apply(Request::SetChildLock(true)).unwrap();
    assert_eq!(
        keys.gesture(true, Some(3), &mut ctl),
        Some(Effect::LockedTouch)
    );
    assert_eq!(ctl.settings().mode, Mode::Auto);
    ctl.apply(Request::SetChildLock(false)).unwrap();
    for _ in 0..7 {
        assert_eq!(keys.gesture(true, Some(5), &mut ctl), None);
    }
    assert_eq!(keys.gesture(false, Some(5), &mut ctl), None);
    for _ in 0..7 {
        assert_eq!(keys.gesture(true, Some(5), &mut ctl), None);
    }
    assert!(ctl.settings().power);
    assert_eq!(
        keys.gesture(true, Some(5), &mut ctl),
        Some(Effect::SetPower(false))
    );
    assert!(!ctl.settings().power);
}

#[test]
fn a_key_that_cannot_be_read_for_long_is_dropped() {
    for (outage, expected) in [(480, Some(Effect::ChildLock(true))), (500, None)] {
        let (_, mut ctl) = Front::for_product(Identity::default(), 0, settings(), &MEB1).unwrap();
        let mut keys = Controls::new(&MEB1);
        keys.sample(0, 0, &mut ctl);
        keys.sample(100, 2, &mut ctl);
        keys.unknown(200);
        keys.unknown(200 + outage);
        // Readable again, by now after the time of a hold.
        assert_eq!(keys.sample(7200, 2, &mut ctl), expected, "{outage} ms");
        assert_eq!(keys.sample(7300, 0, &mut ctl), None);
        // The next key counts.
        assert!(ctl.settings().child_lock == expected.is_some());
        keys.sample(8000, 8, &mut ctl);
        assert!(keys.sample(8100, 0, &mut ctl).is_some());
    }
}
