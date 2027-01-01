//! Particle frames, sensor identity, power and loss of readings.
//! dialogue.rs also runs from segmented.rs. diagnostics.rs talks through
//! the normal radio link. The separate particle_diagnostics.rs exercises
//! temporary authorization on a simulation-only RAM probe.
mod harness;

#[path = "harness/auto_policy.rs"]
mod auto_policy;
#[path = "particles/dialogue.rs"]
mod dialogue;
#[path = "particles/oled.rs"]
mod oled;
#[path = "harness/particle_uart.rs"]
mod particle_uart;

#[path = "particles/diagnostics.rs"]
mod bridge;

#[path = "particles/air_control.rs"]
mod air_control;
#[path = "particles/frames.rs"]
mod frames;
#[path = "particles/particle_sensor.rs"]
mod particle_sensor;

crate::scenarios! { [mb3] {
    frames::pm_reading_reaches_air_telemetry,
    frames::header_0x42_readings_are_corrected_over_the_whole_range,
    frames::auto_uses_the_corrected_pm25_on_startup,
    frames::corrupt_frames_are_ignored,
    frames::sensor_silence_falls_back_to_the_no_reading_speed,
    frames::parser_resynchronises_after_garbage_and_a_truncated_frame,
    frames::all_three_header_kinds_are_accepted,
    frames::auto_responds_to_clean_h42_after_corrupted_input,
    frames::auto_responds_to_h43_and_h44_measurements,
    frames::manual_mode_ignores_pm25,
    frames::an_open_door_stops_the_fan_under_a_flood_of_sensor_frames,
    frames::sensor_silence_raises_and_clears_the_pm_sensor_fault,
    frames::a_header_0x43_sensor_is_identified_and_streams_again,
    frames::a_sensor_swapped_while_running_is_noticed,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    particle_sensor::contact_stop_during_a_particle_flood,
    air_control::auto_uses_the_corrected_pm25_on_startup,
    air_control::corrupt_frames_expire_and_valid_frames_restore_the_motor,
    air_control::sensor_silence_raises_and_clears_the_pm_sensor_fault,
    air_control::favorite_keeps_its_speed_while_air_reports_change,
} }

mod manual {
    // Smartmi has no Manual preset.
    crate::scenarios! { [meb1, mb5, vb4] {
        air_control::manual_mode_ignores_pm25,
    } }
}

mod interchangeable_sensor {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        particle_sensor::names_its_particle_sensor,
        particle_sensor::auto_uses_only_the_current_h44_index,
    } }
}

mod sensor_line {
    crate::scenarios! { [mb5, vb4] {
        particle_sensor::reads_particles_through_the_sensor_line,
        particle_sensor::notices_a_dead_sensor_in_the_dark,
    } }
}

mod continuous_while_on {
    // These boards run the sensor with the motor even if the display is dark.
    // The 4 and 4 Pro have the periodic wake test above.
    crate::scenarios! { [mb3, meb1, za1] {
        air_control::a_dark_panel_keeps_the_sensor_live_and_detects_a_lost_stream,
    } }
}

mod supply {
    crate::scenarios! { [meb1] {
        particle_sensor::powers_its_sensor_and_motor,
        particle_sensor::rotor_receives_the_full_grace_after_supply_preparation,
    } }
}

mod power {
    crate::scenarios! { [za1] {
        particle_sensor::powers_its_sensor,
    } }
}

#[test]
fn h42_range_and_length_follow_the_wire_contract() {
    use harness::unit::{Setup, Unit};
    let mut u = Unit::silent(Setup::default());
    let (one, high) = match u.id {
        "mb3" => (1, 999),
        "za1" => (0, 600),
        _ => (0, 999),
    };
    oled::start(&mut u).h42_wire_range(one, high);
}

/// H44 needs no calibration on any of the five controllers. Observe a real
/// transmitted frame in each phase so a sleeping sensor cannot pass the test.
#[test]
fn only_complete_frames_with_a_good_checksum_replace_the_reading() {
    use harness::unit::{MiioLink, Setup, Unit};
    let mut u = Unit::new(Setup::default());
    u.on();
    let (service, field) = u.ids().pm25;
    assert_eq!(u.get(service, field), "60");
    let before = {
        let b = &mut u.board.b;
        let mut p = b.pms.borrow_mut();
        p.corrupt_checksum = true;
        p.pm25 = 200;
        p.frames_sent
    };
    u.run(2000);
    assert!(u.board.b.pms.borrow().frames_sent > before);
    assert_eq!(u.get(service, field), "60", "accepted a bad checksum");
    {
        let b = &mut u.board.b;
        let now = b.now_ps();
        let mut p = b.pms.borrow_mut();
        p.send_garbage(now, 7);
        p.send_truncated(now, 20);
        p.corrupt_checksum = false;
        p.pm25 = 120;
    };
    u.run(3500);
    assert_eq!(u.get(service, field), "120", "failed to resynchronize");
    assert_eq!(u.resets(), 0);
}

mod cubic {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        oled::calibration_and_replacement,
        oled::passive_and_silent,
    } }
}

mod diagnostics {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        bridge::passive_capture_preserves_every_byte,
        bridge::radio_cannot_grant_transmit_authority,
        bridge::capture_observes_identification_and_hot_swap,
        bridge::unattended_overflow_preserves_the_interlock,
    } }
}

mod recovery {
    crate::scenarios! { [mb3, mb5, vb4] {
        oled::ignored_wake_requires_a_full_pulse,
    } }
}

mod standby {
    crate::scenarios! { [meb1, mb5, vb4, za1] {
        oled::sleep_precedes_power_down_and_wake_follows_enable,
    } }
}

/// The five OLED controllers support eight sources and source pages.
/// The one-slot UART cases are in segmented/air.rs.
#[path = "particles/external_air.rs"]
mod external_air;
#[path = "particles/source_display.rs"]
mod source_display;

mod cooperative_auto {
    crate::scenarios! { [mb3, meb1, mb5, vb4, za1] {
        external_air::companion_vectors_keep_the_local_reading_private_to_its_sensor,
        external_air::independent_expiry_and_radio_reconnection,
        external_air::split_masses_share_only_their_overlapping_lifetimes,
        external_air::binding_tvoc_respects_filter_selection_and_expiry,
        external_air::carbon_policy_survives_session_replacement,
        external_air::custom_uses_the_peer_measurement_and_local_motor_range,
        external_air::peers_do_not_recirculate_the_disappearing_maximum,
        external_air::full_registry_under_capture_and_contact_load,
        external_air::local_fault_and_update_override_cooperation,
        source_display::binding_indicates_the_demand_source,
        source_display::source_pages_and_cancellation,
        source_display::normal_controls_keep_priority,
    } }
}
