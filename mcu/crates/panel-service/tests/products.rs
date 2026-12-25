//! Exercise the selected controller, shared renderer and real host-link parser.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use display_core::Interface;
use embassy_futures::block_on;
use link_service::{Front, Identity, LINE_OUT, Snapshot};
use panel_service::{ProductPanel, status};
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::{MB5, MEB1, Product, VB4, ZA1};
use purifier_ui::{
    NetUi,
    art::{self, Art},
    screens::ModeView,
};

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

fn panel(product: &'static Product) -> ProductPanel {
    let art: &'static Art = match product.wire.model {
        "zhimi.airp.meb1" => &art::ELITE,
        "zhimi.airp.mb5" => &art::FOUR,
        "zhimi.airp.vb4" => &art::FOUR_PRO,
        _ => &art::SMARTMI,
    };
    ProductPanel::new(product, art)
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
    for (product, startup, columns, rows) in [
        (&MEB1, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&MB5, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&VB4, 18, [0x15, 0, 63], [0x75, 0, 95]),
        (&ZA1, 25, [0x21, 16, 79], [0x22, 0, 95]),
    ] {
        let mut bus = Bus::default();
        let mut panel = panel(product);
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
        let expected = frame.clone();
        let before = packets.len();
        block_on(panel.tick(100, &st, &mut bus)).unwrap();
        assert_eq!(before, bus.packets.len());
        st.powered = false;
        block_on(panel.tick(200, &st, &mut bus)).unwrap();
        assert_eq!(bus.packets.last(), Some(&(false, vec![0xae])));
        st.powered = true;
        block_on(panel.tick(300, &st, &mut bus)).unwrap();
        assert_eq!(bus.packets[before + 3], (true, expected));
    }
}

#[test]
fn failure_reinitializes_the_selected_driver_with_a_new_borrow() {
    for product in [&MEB1, &MB5, &VB4, &ZA1] {
        let mut panel = panel(product);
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
        let mut panel = panel(product);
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

use panel_service::{Controls, Effect, HeldKey, Host};
use purifier_core::{FilterLife, Request};
use purifier_ui::{HoldAction, Note, Overlay};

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
    let mut panel = panel(&ZA1);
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

#[test]
fn a_hold_shows_its_ring_from_one_second_until_the_key_is_up() {
    for (product, pairing) in [(&MEB1, 8), (&MB5, 4), (&VB4, 4)] {
        let (link, mut ctl) =
            Front::for_product(Identity::default(), 0, settings(), product).unwrap();
        let mut keys = Controls::new(product);
        let mut panel = panel(product);
        keys.sample(0, 0, &mut ctl);
        for (from, key, action) in [
            (1_000, 2, HoldAction::Lock(true)),
            (10_000, pairing, HoldAction::Pairing { unlock: false }),
        ] {
            keys.sample(from, key, &mut ctl);
            for (after, ring) in [(999, None), (1_000, Some(73)), (3_500, Some(256))] {
                let now = from + after;
                assert_eq!(keys.sample(now, key, &mut ctl), None);
                panel.holding(now, keys.held(now, ctl.settings()), &link);
                let shown = panel.ui().overlay(now).map(|o| match o {
                    Overlay::Hold {
                        action: a, steps, ..
                    } => {
                        assert_eq!(a, action);
                        steps
                    }
                    other => panic!("{other:?}"),
                });
                assert_eq!(shown, ring, "{after}");
            }
            // Released before its time: no action for the lock, and no ring.
            keys.sample(from + 3_600, 0, &mut ctl);
            panel.holding(from + 3_600, keys.held(from + 3_600, ctl.settings()), &link);
            assert_eq!(panel.ui().overlay(from + 3_600), None);
        }
        // The power key has no hold, and the child lock blocks pairing.
        keys.sample(20_000, 1, &mut ctl);
        assert_eq!(keys.held(23_000, ctl.settings()), None);
        keys.sample(23_000, 0, &mut ctl);
        ctl.apply(Request::SetChildLock(true)).unwrap();
        keys.sample(30_000, pairing, &mut ctl);
        assert_eq!(keys.held(33_000, ctl.settings()), None);
    }
}

#[test]
fn power_on_at_the_unit_shows_the_filter_once_and_the_network_does_not() {
    let (mut link, mut ctl) = Front::for_product(Identity::default(), 0, settings(), &VB4).unwrap();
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
    let (mut other, _) = Front::for_product(Identity::default(), 0, settings(), &VB4).unwrap();
    for (now, on, shown) in [(7_000, false, None), (8_000, true, filter)] {
        ctl.apply(Request::SetPower(on)).unwrap();
        panel.feedback(now, Effect::SetPower(on), &mut other);
        assert_eq!(step(now, &mut panel, ctl.settings(), &known), shown);
    }
}

#[test]
fn the_status_carries_the_functions_the_second_reading_and_the_cover() {
    for (product, second) in [(&MEB1, 2), (&MB5, 2), (&VB4, 2), (&ZA1, 1)] {
        let (mut link, ctl) =
            Front::for_product(Identity::default(), 0, settings(), product).unwrap();
        link.product.coarse = Some(30);
        link.product.gas = Some(61);
        link.product.grille_open = true;
        (
            link.product.ionizer,
            link.product.plasma.on,
            link.product.uv,
        ) = (true, true, true);
        let st =
            panel(product).status_from_link(0, &mut link, ctl.settings(), &Snapshot::default());
        assert_eq!(st.second, Some(second));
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

/// Identity lines answered, then every poll with `down none` until `end`.
fn serve(
    link: &mut Front,
    ctl: &mut purifier_core::Controller,
    from: u64,
    end: u64,
) -> Vec<String> {
    let mut lines = Vec::new();
    for now in (from..end).step_by(50) {
        let mut out = [0; link_service::LINE_OUT];
        let snap = link_service::Snapshot::default();
        if let Some(line) = link.poll_tx(now, ctl.settings(), snap, &mut out) {
            let line = String::from_utf8_lossy(line).trim_end().to_owned();
            let answer: &[u8] = if line == "get_down" {
                b"down none\r"
            } else {
                b"ok\r"
            };
            link.on_bytes(now, answer, ctl);
            if line != "get_down" {
                lines.push(line);
            }
        }
    }
    lines
}

/// The next poll is answered with a read of 91:1.
fn probe(link: &mut Front, ctl: &mut purifier_core::Controller, from: u64) {
    for now in (from..from + 1_000).step_by(50) {
        let mut out = [0; link_service::LINE_OUT];
        let snap = link_service::Snapshot::default();
        match link.poll_tx(now, ctl.settings(), snap, &mut out) {
            Some(b"get_down\r") => {
                return link.on_bytes(now, b"down get_properties 91 1\r", ctl);
            }
            Some(_) => link.on_bytes(now, b"ok\r", ctl),
            None => {}
        }
    }
    panic!("no poll");
}

#[test]
fn the_rear_key_resets_the_network_of_an_original_host_only() {
    for (product, key) in [(&MEB1, 8), (&MB5, 4), (&VB4, 4)] {
        let hold = |link: &mut Front, ctl: &mut purifier_core::Controller, at: u64| {
            let (mut keys, mut panel) = (Controls::new(product), panel(product));
            keys.sample(at, 0, ctl);
            keys.sample(at, key, ctl);
            serve(link, ctl, at, at + 7_000);
            panel.holding(at + 7_000, keys.held(at + 7_000, ctl.settings()), link);
            let ring = panel.ui().overlay(at + 7_000);
            let effect = keys.sample(at + 7_001, key, ctl).unwrap();
            assert_eq!(effect, Effect::Pairing);
            panel.feedback(at + 7_001, effect, link);
            let lines = serve(link, ctl, at + 7_050, at + 9_000);
            (ring, lines.iter().filter(|l| *l == "restore").count())
        };
        let reset = |ring| {
            matches!(
                ring,
                Some(Overlay::Hold {
                    action: HoldAction::NetworkReset { .. },
                    ..
                })
            )
        };
        let new = || Front::for_product(Identity::default(), 0, settings(), product).unwrap();

        // An original host, but not in the first half minute.
        let (mut link, mut ctl) = new();
        serve(&mut link, &mut ctl, 0, 10_000);
        let (ring, sent) = hold(&mut link, &mut ctl, 10_000);
        assert!(!reset(ring) && sent == 0);
        serve(&mut link, &mut ctl, 19_000, 40_000);
        let (ring, sent) = hold(&mut link, &mut ctl, 40_000);
        assert!(reset(ring) && sent == 1);

        // Ours: it has read 91:1. Not even when it has been quiet and is back.
        let (mut link, mut ctl) = new();
        serve(&mut link, &mut ctl, 0, 5_000);
        probe(&mut link, &mut ctl, 5_000);
        assert!(link.extended());
        serve(&mut link, &mut ctl, 6_000, 40_000);
        assert_eq!(hold(&mut link, &mut ctl, 40_000).1, 0);
        serve(&mut link, &mut ctl, 60_000, 100_000);
        assert!(!link.extended());
        let (ring, sent) = hold(&mut link, &mut ctl, 100_000);
        assert!(!reset(ring) && sent == 0);

        // Ours in place of an original one, before it has read 91:1.
        let (mut link, mut ctl) = new();
        serve(&mut link, &mut ctl, 0, 50_000);
        assert!(link.plain_host(50_000));
        serve(&mut link, &mut ctl, 53_000, 54_000);
        let (ring, sent) = hold(&mut link, &mut ctl, 54_000);
        assert!(!reset(ring) && sent == 0);
    }
}

/// Hold a pair of keys for `ms`, one key 100 ms ahead of the other. What came of it.
fn hold_pair(
    product: &'static Product,
    host: Host,
    locked: bool,
    ms: u64,
) -> (Option<Effect>, bool) {
    let pair = if product.wire.model == MEB1.wire.model {
        6
    } else {
        3
    };
    let first = pair & !(pair - 1);
    let mut initial = settings();
    initial.child_lock = locked;
    let (_, mut ctl) = Front::for_product(Identity::default(), 0, initial, product).unwrap();
    let mut keys = Controls::new(product);
    keys.set_host(host);
    keys.sample(0, 0, &mut ctl);
    keys.sample(10, first, &mut ctl);
    let mut effects = Vec::new();
    for at in (110..=110 + ms).step_by(10) {
        effects.extend(keys.sample(at, pair, &mut ctl));
    }
    // They go up one after the other, and nothing more happens.
    effects.extend(keys.sample(120 + ms, first, &mut ctl));
    effects.extend(keys.sample(130 + ms, 0, &mut ctl));
    assert!(effects.len() <= 1, "{effects:?}");
    (effects.pop(), ctl.settings().child_lock)
}

#[test]
fn two_keys_pair_with_our_companion_and_reset_with_an_original_one() {
    for (product, short) in [(&MEB1, 9900), (&MB5, 6600), (&VB4, 6600), (&ZA1, 6100)] {
        let elite = short == 9900;
        for host in [Host::Unknown, Host::Extended, Host::Original] {
            assert_eq!(hold_pair(product, host, false, short - 100).0, None);
            let early = match host {
                Host::Unknown => None,
                Host::Extended => Some(Effect::Pairing),
                Host::Original => Some(Effect::FactoryReset),
            };
            assert_eq!(hold_pair(product, host, false, short).0, early);
            assert_eq!(hold_pair(product, host, false, 14_900).0, early);
            let full = hold_pair(product, host, false, 15_000).0;
            assert_eq!(full, Some(Effect::FactoryReset));
            // The lock keeps the Elite from it. Elsewhere it comes off to pair.
            let (effect, locked) = hold_pair(product, host, true, 15_000);
            let expected = if elite {
                Effect::LockedTouch
            } else {
                Effect::FactoryReset
            };
            assert_eq!((effect, locked), (Some(expected), true));
        }
        let (effect, locked) = hold_pair(product, Host::Extended, true, short);
        let expected = if elite {
            Effect::LockedTouch
        } else {
            Effect::Pairing
        };
        assert_eq!((effect, locked), (Some(expected), elite));
    }
}

#[test]
fn the_ring_of_two_keys_says_what_comes() {
    let shown = |host, at| {
        let (_, mut ctl) = Front::for_product(Identity::default(), 0, settings(), &VB4).unwrap();
        let mut keys = Controls::new(&VB4);
        keys.set_host(host);
        keys.sample(0, 0, &mut ctl);
        keys.sample(0, 3, &mut ctl);
        keys.held(at, ctl.settings()).map(|h| h.action)
    };
    let pairing = Some(HeldKey::Pairing { unlock: false });
    let reset = |seconds| Some(HeldKey::FactoryReset { seconds });
    assert_eq!(shown(Host::Extended, 900), None);
    assert_eq!(shown(Host::Extended, 6000), pairing);
    assert_eq!(shown(Host::Extended, 7000), reset(8));
    assert_eq!(shown(Host::Original, 5600), reset(1));
    assert_eq!(shown(Host::Unknown, 2000), reset(13));
}
