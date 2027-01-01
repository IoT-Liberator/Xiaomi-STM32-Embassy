//! MIIO startup, commands, settings retention and host loss.
mod harness;

#[path = "link/actions.rs"]
mod actions;
#[path = "link/contact_events.rs"]
mod contact_events;
#[path = "link/host_commands.rs"]
mod host_commands;
#[path = "link/operator_commands.rs"]
mod operator_commands;
#[path = "link/panel_events.rs"]
mod panel_events;
#[path = "link/property_ranges.rs"]
mod property_ranges;
#[path = "link/radio_buffers.rs"]
mod radio_buffers;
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
    property_ranges::range_queries_follow_the_sensor_without_changing_settings,
    host_commands::a_command_cannot_exceed_the_levels_the_rate_limit_or_the_door,
    host_commands::host_loss_keeps_the_fan_running_and_the_interlock_alive,
    host_commands::an_open_door_stops_the_fan_under_garbage_on_the_link,
    host_commands::a_short_door_pulse_under_link_noise_preserves_the_contact_policy,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    host_commands::the_probe_arms_service_91,
    property_ranges::range_queries_follow_the_sensor_without_changing_settings,
    host_commands::host_loss_keeps_the_fan_running_and_the_interlock_alive,
    host_commands::an_open_door_stops_the_fan_under_garbage_on_the_link,
    host_commands::a_short_door_pulse_under_link_noise_preserves_the_contact_policy,
    contact_events::a_short_contact_pulse_stops_the_fan_and_reports_only_wired_events,
    contact_events::a_contact_present_at_start_is_not_an_opening,
    actions::the_filter_action_respects_tag_ownership_and_the_wire_map,
    contact_events::a_sustained_contact_is_reported_once_and_rearms_after_closing,
    operator_commands::invalid_favorite_in_a_batch_does_not_consume_the_following_setting,
    operator_commands::a_local_mode_tap_invalidates_an_earlier_settings_request,
    operator_commands::an_ordinary_mode_request_supersedes_a_pending_curve_switch,
    operator_commands::out_of_range_favorites_never_reach_the_motor,
    host_commands::a_speed_burst_obeys_the_motor_change_interval,
    start_and_link::the_first_host_command_follows_verified_restore,
    start_and_link::starts_answers_the_host_and_drives_its_fan,
    start_and_link::elf_starts_answers_the_host_and_drives_its_fan,
    start_and_link::reads_its_sensors_and_keeps_its_settings,
    start_and_link::elf_reads_its_sensors_and_keeps_its_settings,
    start_and_link::restores_its_settings_and_preserves_a_foreign_image,
    start_and_link::starts_with_saved_power_and_stops_for_an_update,
    start_and_link::elf_starts_with_saved_power_and_stops_for_an_update,
    start_and_link::runs_with_every_device_live,
    start_and_link::elf_starts_in_auto_with_every_device_live,
    start_and_link::describes_its_program,
} }

mod conditional {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        operator_commands::a_conditional_start_consumes_its_generation_exactly_once,
        operator_commands::a_conditional_command_cannot_arm_a_start_through_an_open_contact,
    } }
}

mod manual {
    crate::scenarios! { [meb1, mb5, vb4] {
        actions::the_manual_level_action_wraps_from_three_to_one,
    } }
}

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

mod opening_edges {
    crate::scenarios! { [mb5] {
        contact_events::opening_arms_the_contact_edges,
    } }
}
