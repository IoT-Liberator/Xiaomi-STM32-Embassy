//! Panel frames, key combinations, status lights and motor fault recovery.
mod harness;

#[path = "display/oled_frames.rs"]
mod oled_frames;
#[path = "display/panel_and_lights.rs"]
mod panel_and_lights;

crate::scenarios! { [mb3] {
    oled_frames::panel_starts_like_stock_and_shows_the_boot_screen,
    oled_frames::the_boot_logo_stays_bright_and_then_applies_the_requested_dark_setting,
    oled_frames::panel_follows_brightness_and_power,
    oled_frames::a_touch_leaves_the_panel_dark_while_powered_off,
    oled_frames::pairing_code_is_drawn_and_hidden,
    oled_frames::a_window_without_a_code_marks_the_main_screen,
    oled_frames::identify_beeps_once_and_blinks_the_dark_panel,
    oled_frames::a_malformed_pairing_code_is_refused,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    panel_and_lights::sends_our_companion_no_restore_when_two_keys_are_held,
    panel_and_lights::shows_the_pictures_of_the_model,
    panel_and_lights::a_local_power_cycle_clears_the_motor_latch,
} }

mod lit_keys {
    crate::scenarios! { [meb1, za1] {
        panel_and_lights::shows_the_air_and_lights_its_keys,
    } }
}

mod two_lights {
    crate::scenarios! { [mb5, vb4] {
        panel_and_lights::resets_the_network_of_an_original_host,
        panel_and_lights::shows_the_air_in_two_lights,
        panel_and_lights::restarts_a_stalled_fan_only_from_the_panel,
    } }
}
