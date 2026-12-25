//! The keys and gestures of the Elite, 4, 4 Pro and Smartmi: taps, long presses and the child lock.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod product;

use link_service::{Front, Identity, Snapshot};
use panel_service::{Controls, Effect};
use product::{panel, settings};
use purifier_core::{FilterLife, Mode, Request};
use purifier_profiles::wire::{MB5, MEB1, VB4, ZA1};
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
