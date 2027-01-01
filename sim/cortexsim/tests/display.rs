//! Panel frames, key combinations, status lights and motor fault recovery.
mod harness;

#[path = "display/keys.rs"]
mod keys;
#[path = "display/oled_frames.rs"]
mod oled_frames;
#[path = "display/panel_and_lights.rs"]
mod panel_and_lights;
#[path = "display/touch.rs"]
mod touch;

mod touch_controller {
    crate::scenarios! { [mb3, meb1] {
        touch::the_touch_interrupt_leaves_pending_motor_and_door_edges_armed,
    } }
}

mod touch_matrix {
    crate::scenarios! { [meb1] {
        touch::polls_only_a_held_pad_and_catches_a_missed_release,
        touch::a_long_bus_outage_cancels_the_press_and_allows_the_next_tap,
    } }
}

crate::scenarios! { [mb3] {
    oled_frames::panel_starts_like_stock_and_shows_the_boot_screen,
    oled_frames::the_boot_logo_stays_bright_and_then_applies_the_requested_dark_setting,
    oled_frames::panel_follows_brightness_and_power,
    oled_frames::a_touch_leaves_the_panel_dark_while_powered_off,
    oled_frames::pairing_code_is_drawn_and_hidden,
    oled_frames::a_window_without_a_code_marks_the_main_screen,
    oled_frames::identify_beeps_once_and_blinks_the_dark_panel,
    oled_frames::a_malformed_pairing_code_is_refused,
    panel_and_lights::the_air_band_selects_one_pwm_lamp_and_follows_brightness,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    oled_frames::the_boot_logo_stays_bright_and_then_applies_the_requested_dark_setting,
    oled_frames::panel_follows_brightness_and_power,
    oled_frames::a_window_without_a_code_marks_the_main_screen,
    oled_frames::identify_beeps_once_and_blinks_the_dark_panel,
    oled_frames::a_malformed_pairing_code_is_refused,
    keys::a_power_key_held_at_boot_and_a_bounce_have_no_effect,
    keys::a_hold_fires_once_and_never_taps_on_release,
    keys::mode_taps_visit_every_supported_preset_once,
    keys::rear_taps_cycle_brightness_and_save_the_last_choice,
    keys::child_lock_rejects_taps_until_it_is_cleared,
    keys::the_pair_timer_starts_at_the_second_press,
    keys::a_locked_pair_respects_the_panel_unlock_policy,
    keys::an_off_panel_skips_the_rear_tap,
    keys::the_pair_is_cancelled_when_a_member_is_released_early,
    panel_and_lights::sends_our_companion_no_restore_when_two_keys_are_held,
    panel_and_lights::shows_the_pictures_of_the_model,
    panel_and_lights::a_local_power_cycle_clears_the_motor_latch,
} }

/// The H44 layout changes the bar and Auto index, never the PM10 field
/// read by the companion for Matter. Exercise the same frame on every OLED.
#[test]
fn h44_bar_tracks_the_index_while_pm10_stays_numeric() {
    use harness::unit::{MiioLink, Setup, Unit};
    let mut u = Unit::silent(Setup::default());
    u.board.b.pms.borrow_mut().period_ms = 0;
    u.run(3500);
    u.on();
    for (selector, index, lit) in [(1, "39", 3), (0, "8", 1)] {
        {
            let b = &mut u.board.b;
            let mut p = b.pms.borrow_mut();
            (p.header, p.pm25, p.pm10, p.words[0], p.words[9]) = (0x44, 20, 80, 8, selector);
        };
        u.send_particle_frame();
        u.run(500);
        assert_eq!(u.get(91, 11), "80");
        assert_eq!(u.get(91, 15), index);
        let frame = u.frame();
        let bright = frame[60 * 128 + 116];
        assert!(bright > 0);
        let segments = (0..4)
            .filter(|i| frame[(60 - 11 * i) * 128 + 116] == bright)
            .count();
        assert_eq!(segments, lit, "{} selector {selector}", u.id);
    }
}

mod interchangeable_sensor {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        oled_frames::the_bar_tracks_fresh_pm10_and_falls_back_to_pm25,
        oled_frames::the_bar_distinguishes_the_coarse_index_from_pm10,
    } }
}

mod secondary_display {
    // The simulated gas probe is optional on Elite.
    crate::scenarios! { [meb1, za1] {
        oled_frames::coarse_precedes_tvoc_and_loss_of_coarse_restores_tvoc,
    } }
}

mod lit_keys {
    crate::scenarios! { [meb1, za1] {
        panel_and_lights::shows_the_air_and_lights_its_keys,
    } }
}

mod pairing_button {
    crate::scenarios! { [meb1, mb5, vb4] {
        panel_and_lights::resets_the_network_of_an_original_host,
    } }
}

mod two_lights {
    crate::scenarios! { [mb5, vb4] {
        panel_and_lights::shows_the_air_in_two_lights,
        panel_and_lights::restarts_a_stalled_fan_only_from_the_panel,
    } }
}

/// The pairing page is common to the five panels. A changing frame alone
/// cannot distinguish this code from a clock tick or a brightness overlay.
#[test]
fn the_pairing_picture_is_exact_and_disappears_on_cancel_or_expiry() {
    use harness::unit::{MiioLink, Unit};
    let mut u = Unit::new(Default::default());
    u.on();
    let (size, reference) = harness::golden("qr_pairing");
    assert_eq!(size, (128, 96));
    let matches_qr = |frame: &[u8]| {
        assert_eq!(frame.len(), reference.len());
        // The countdown is to the right of the QR, which fills the left 87 columns.
        (0..96).all(|row| {
            let at = row * 128;
            frame[at..at + 87] == reference[at..at + 87]
        })
    };
    assert!(!matches_qr(&u.frame()));
    u.change(91, 20, r#""298,00000000000,0000-000-0000""#);
    u.run(300);
    let shown = u.frame();
    assert_eq!(shown.len(), reference.len());
    let diff = shown.iter().zip(&reference).filter(|(p, q)| p != q).count();
    assert_eq!(diff, 0, "pixels different from qr_pairing");
    u.change(91, 20, r#""""#);
    u.run(300);
    assert!(!matches_qr(&u.frame()), "code remained after cancellation");
    u.change(91, 20, r#""1,00000000000,0000-000-0000""#);
    u.run(300);
    assert!(matches_qr(&u.frame()), "one-second request was ignored");
    u.run(1000);
    assert!(!matches_qr(&u.frame()), "expired code remained on screen");
}

#[path = "display/serial_gestures.rs"]
mod serial_gestures;

mod gesture_receiver {
    crate::scenarios! { [za1] {
        serial_gestures::serial_gestures_need_complete_frames_and_resynchronize,
        serial_gestures::disabled_or_locked_gestures_do_not_change_settings,
        serial_gestures::stopping_by_gesture_needs_eight_consecutive_valid_ids,
    } }
}
