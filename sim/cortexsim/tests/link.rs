//! MIIO startup, commands, settings retention and host loss.
mod harness;

#[path = "link/contact_events.rs"]
mod contact_events;
#[path = "link/host_commands.rs"]
mod host_commands;
#[path = "link/start_and_link.rs"]
mod start_and_link;

/// Check the first exchange before negotiating extensions on every product.
#[test]
fn the_firmware_names_its_model_and_leaves_service_91_out_before_the_probe() {
    use harness::unit::{MiioLink, Unit};
    Unit::startup().check_startup();
}

crate::scenarios! { [mb3] {
    host_commands::the_probe_arms_service_91,
    host_commands::a_command_cannot_exceed_the_levels_the_rate_limit_or_the_door,
    host_commands::host_loss_keeps_the_fan_running_and_the_interlock_alive,
    host_commands::an_open_door_stops_the_fan_under_garbage_on_the_link,
    host_commands::a_short_door_pulse_under_link_noise_preserves_the_contact_policy,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    host_commands::the_probe_arms_service_91,
    host_commands::host_loss_keeps_the_fan_running_and_the_interlock_alive,
    host_commands::an_open_door_stops_the_fan_under_garbage_on_the_link,
    host_commands::a_short_door_pulse_under_link_noise_preserves_the_contact_policy,
    contact_events::a_short_contact_pulse_stops_the_fan_and_reports_only_wired_events,
    contact_events::a_contact_present_at_start_is_not_an_opening,
    host_commands::a_speed_burst_obeys_the_motor_change_interval,
    start_and_link::the_first_host_command_follows_verified_restore,
    start_and_link::starts_answers_the_host_and_drives_its_fan,
    start_and_link::reads_its_sensors_and_keeps_its_settings,
    start_and_link::restores_its_settings_and_preserves_a_foreign_image,
    start_and_link::starts_with_saved_power_and_stops_for_an_update,
    start_and_link::runs_with_every_device_live,
    start_and_link::describes_its_program,
} }

mod areas {
    crate::scenarios! { [mb5, vb4] {
        start_and_link::answers_band_country_timer_and_areas,
    } }
}

mod unanswered {
    crate::scenarios! { [meb1, mb5, vb4, za1] {
        contact_events::an_unanswered_contact_event_gets_three_attempts,
    } }
}
