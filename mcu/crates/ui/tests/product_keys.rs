//! The keys and gestures of the five OLED panels.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

mod product;

use link_service::Snapshot;
use product::{KeyRig, settings};
use purifier_core::{FilterLife, Mode, Request};
use purifier_profiles::Model;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
const MB5: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
const ZA1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Za1.expect_buffered());
use purifier_ui::panel::{Effect, Input};
use purifier_ui::{Note, Overlay};

#[test]
fn a_burst_of_mode_taps_during_display_recovery_uses_acquisition_time() {
    for (product, mode, tap) in [
        (&MB3, 1, 50),
        (&MEB1, 2, 21),
        (&MB5, 2, 30),
        (&VB4, 2, 30),
        (&ZA1, 1, 50),
    ] {
        let (_, mut ctl) = product::session(product, settings());
        let mut keys = KeyRig::new(product);
        keys.sample(0, 0, &mut ctl);
        // All 20 transitions precede a single display retry at 1000 ms.
        // Each qualified tap must reach the controller exactly once.
        for at in (10..910).step_by(90) {
            assert_eq!(keys.sample(at, mode, &mut ctl), None);
            assert_eq!(
                keys.sample(at + tap, 0, &mut ctl),
                Some(Effect::NextMode),
                "{}",
                product.wire.model
            );
        }
        assert_eq!(
            keys.chirps,
            if [MB3.wire.model, ZA1.wire.model].contains(&product.wire.model) {
                10
            } else {
                0
            }
        );
        assert_eq!(
            ctl.settings().mode,
            if product.wire.model == ZA1.wire.model {
                Mode::Sleep
            } else {
                Mode::Manual
            }
        );
    }
}

#[test]
fn a_delayed_snapshot_cannot_restart_mode_feedback() {
    for (product, mode) in [(&MB3, 1), (&MEB1, 2), (&MB5, 2), (&VB4, 2), (&ZA1, 1)] {
        let (_, mut ctl) = product::session(product, settings());
        let mut keys = KeyRig::new(product);
        keys.sample(0, 0, &mut ctl);
        keys.sample(10, mode, &mut ctl);
        assert_eq!(keys.sample(100, 0, &mut ctl), Some(Effect::NextMode));
        keys.panel
            .status_from_link(950, &mut keys.link, ctl.settings(), &Snapshot::default());
        assert_eq!(
            keys.panel.ui().overlay(2099),
            Some(Overlay::Mode(purifier_ui::screens::ModeView::Sleep))
        );
        assert_eq!(
            keys.panel.ui().overlay(2100),
            None,
            "{}",
            product.wire.model
        );
    }
}

#[test]
fn changing_artwork_does_not_change_key_roles() {
    use purifier_profiles::{catalogue, wire::Product};
    use purifier_ui::art;

    static APPLIANCE: catalogue::Product = catalogue::Product {
        ui: catalogue::Ui::Oled(catalogue::Artwork::Elite),
        ..*Model::Mb3.expect_buffered().product()
    };
    static CONTROL: Product = APPLIANCE.control(Model::Mb3.expect_buffered());

    let (_, mut ctl) = product::session(&CONTROL, settings());
    let mut keys = KeyRig::new(&CONTROL);
    assert!(std::ptr::eq(keys.panel.ui().profile().art, &art::ELITE));
    assert_eq!(keys.sample(0, 0, &mut ctl), None);
    // The rear key remains the 3H brightness key after artwork changes.
    assert_eq!(keys.sample(100, 2, &mut ctl), None);
    assert_eq!(keys.sample(190, 0, &mut ctl), Some(Effect::NextBrightness));
}

#[test]
fn the_same_touch_and_rear_keys_work_without_a_display() {
    use purifier_profiles::{catalogue, wire::Product};

    static APPLIANCE: catalogue::Product = catalogue::Product {
        ui: catalogue::Ui::None,
        ..*Model::Mb3.expect_buffered().product()
    };
    static CONTROL: Product = APPLIANCE.control(Model::Mb3.expect_buffered());
    let mut keys = KeyRig::new(&CONTROL);
    let (_, mut ctl) = product::session(&CONTROL, settings());
    assert!(!keys.panel.has_display());
    assert_eq!(keys.sample(0, 0, &mut ctl), None);
    assert_eq!(keys.sample(100, 1, &mut ctl), None);
    assert_eq!(keys.sample(190, 0, &mut ctl), Some(Effect::NextMode));
    assert_eq!(keys.sample(300, 2, &mut ctl), None);
    assert_eq!(keys.sample(390, 0, &mut ctl), Some(Effect::NextBrightness));
    assert_eq!(keys.chirps, 2);
}

#[test]
fn elite_taps_use_four_separate_channels_and_a_three_state_brightness() {
    let (_, mut ctl) = product::session(&MEB1, settings());
    let mut keys = KeyRig::new(&MEB1);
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
    assert_eq!(keys.plasma, 1);
    assert_eq!(keys.sample(2_000, 0, &mut ctl), None);
    assert_eq!(keys.plasma, 1);
    assert_eq!(ctl.settings().mode, Mode::Sleep);
    assert_eq!(ctl.settings().brightness, 1);
    assert!(!ctl.settings().power);
    assert_eq!(keys.gesture(true, 3, &mut ctl), None);
}

#[test]
fn fourth_generation_power_mode_and_display_are_independent() {
    for product in [&MB5, &VB4] {
        let (_, mut ctl) = product::session(product, settings());
        let mut keys = KeyRig::new(product);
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
        assert_eq!(keys.plasma, 0);
    }
}

#[test]
fn a_long_press_changes_the_lock_once_and_locked_taps_leave_settings_alone() {
    for (product, duration) in [(&MEB1, 7001), (&MB5, 7000), (&VB4, 7000)] {
        let (_, mut ctl) = product::session(product, settings());
        let mut keys = KeyRig::new(product);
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
    let (_, mut ctl) = product::session(&ZA1, settings());
    let mut keys = KeyRig::new(&ZA1);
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
    assert_eq!(keys.gesture(true, 3, &mut ctl), None);
    keys.sample(2700, 1, &mut ctl);
    assert_eq!(keys.sample(2750, 0, &mut ctl), Some(Effect::SetPower(true)));
}

#[test]
fn smartmi_gestures_change_pages_cycle_both_ways_and_stop_only_on_the_eighth() {
    let (_, mut ctl) = product::session(&ZA1, settings());
    let mut keys = KeyRig::new(&ZA1);
    let snap = Snapshot {
        filter: Some(FilterLife {
            life_pct: 60,
            used_hours: 5,
        }),
        ..Snapshot::default()
    };
    for (id, overlay) in [(2, Some(Overlay::Note(Note::FilterLife(60)))), (1, None)] {
        assert!(keys.gesture(true, id, &mut ctl).is_some());
        keys.panel
            .status_from_link(100, &mut keys.link, ctl.settings(), &snap);
        assert_eq!(keys.panel.ui().overlay(100), overlay);
        assert_eq!(ctl.settings(), settings());
    }
    for (id, mode) in [
        (4, Mode::Favorite),
        (3, Mode::Auto),
        (3, Mode::Sleep),
        (4, Mode::Auto),
    ] {
        assert_eq!(
            keys.gesture(true, id, &mut ctl),
            Some(if id == 4 {
                Effect::PreviousMode
            } else {
                Effect::NextMode
            })
        );
        assert_eq!(ctl.settings().mode, mode);
    }
    ctl.apply(Request::SetChildLock(true)).unwrap();
    assert_eq!(keys.gesture(true, 3, &mut ctl), Some(Effect::LockedTouch));
    assert_eq!(ctl.settings().mode, Mode::Auto);
    ctl.apply(Request::SetChildLock(false)).unwrap();
    for _ in 0..7 {
        assert_eq!(keys.gesture(true, 5, &mut ctl), None);
    }
    assert_eq!(keys.gesture(false, 5, &mut ctl), None);
    for _ in 0..7 {
        assert_eq!(keys.gesture(true, 5, &mut ctl), None);
    }
    assert!(ctl.settings().power);
    assert_eq!(
        keys.gesture(true, 5, &mut ctl),
        Some(Effect::SetPower(false))
    );
    assert!(!ctl.settings().power);
    assert_eq!(keys.chirps, 0);
}

#[test]
fn a_key_that_cannot_be_read_for_long_is_dropped() {
    for (outage, expected) in [(480, Some(Effect::ChildLock(true))), (500, None)] {
        let (_, mut ctl) = product::session(&MEB1, settings());
        let mut keys = KeyRig::new(&MEB1);
        keys.sample(0, 0, &mut ctl);
        keys.sample(100, 2, &mut ctl);
        keys.input(200, Input::Mask(None), &mut ctl);
        keys.input(200 + outage, Input::Mask(None), &mut ctl);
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
fn rear_hold_uses_the_action_threshold_even_when_the_ring_is_full() {
    for (product, rear, after) in [(&MEB1, 8, 7001), (&MB5, 4, 7000), (&VB4, 4, 7000)] {
        let (_, mut ctl) = product::session(product, settings());
        let mut keys = KeyRig::new(product);
        keys.sample(0, 0, &mut ctl);
        keys.sample(100, rear, &mut ctl);
        assert_eq!(keys.sample(99 + after, rear, &mut ctl), None);
        let expected = if after == 7001 { 512 } else { 511 };
        assert!(
            matches!(keys.panel.ui().overlay(99 + after), Some(Overlay::Hold { steps, .. }) if steps == expected)
        );
        assert_eq!(
            keys.sample(100 + after, 0, &mut ctl),
            Some(Effect::PairingKey)
        );
    }
}

#[test]
fn smartmi_rear_taps_have_a_five_second_cutoff_and_ignore_unwired_bits() {
    for (elapsed, expected) in [
        (49, None),
        (50, Some(Effect::NextBrightness)),
        (4999, Some(Effect::NextBrightness)),
        (5000, None),
    ] {
        let (_, mut ctl) = product::session(&ZA1, settings());
        let mut keys = KeyRig::new(&ZA1);
        keys.sample(0, 0, &mut ctl);
        assert_eq!(keys.sample(100, 0xfe, &mut ctl), None);
        assert_eq!(keys.sample(100 + elapsed, 0xfc, &mut ctl), expected);
    }
}

#[test]
fn the_shared_mode_key_still_controls_power_on_the_smartmi_fault_screen() {
    let (_, mut ctl) = product::session(&ZA1, settings());
    let mut keys = KeyRig::new(&ZA1);
    keys.fault = true;
    keys.sample(0, 0, &mut ctl);
    keys.sample(100, 1, &mut ctl);
    // While held it may still become a restart request.
    assert_eq!(keys.sample(2_100, 1, &mut ctl), None);
    assert_eq!(
        keys.sample(3_099, 0, &mut ctl),
        Some(Effect::SetPower(false))
    );
    keys.sample(3_200, 1, &mut ctl);
    assert_eq!(
        keys.sample(3_250, 0, &mut ctl),
        Some(Effect::SetPower(true))
    );
}

#[test]
fn the_3h_restart_mask_matches_the_touch_gesture() {
    use purifier_ui::keys::Key;

    // 3H normally delivers debounced edges. A consumer of the logical mask
    // must not be told to restart the fan with the back button instead.
    for (key, expected) in [(Key::Touch, Some(Effect::RestartFan)), (Key::Back, None)] {
        let (_, mut ctl) = product::session(&MB3, settings());
        let mut keys = KeyRig::new(&MB3);
        keys.fault = true;
        let mask = 1 << key.id();
        keys.sample(0, 0, &mut ctl);
        keys.sample(100, mask, &mut ctl);
        keys.sample(3_100, 0, &mut ctl);
        assert_eq!(keys.sample(3_200, mask, &mut ctl), expected);
    }
}
