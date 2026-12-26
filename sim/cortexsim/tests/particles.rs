//! Particle frames, sensor identity, power and loss of readings.
mod harness;

#[path = "particles/frames.rs"]
mod frames;
#[path = "particles/particle_sensor.rs"]
mod particle_sensor;

crate::scenarios! { [mb3] {
    frames::pm_reading_reaches_air_telemetry,
    frames::header_0x42_readings_are_corrected_over_the_whole_range,
    frames::auto_mode_follows_pm25_steps,
    frames::corrupt_frames_are_ignored,
    frames::sensor_silence_falls_back_to_the_no_reading_speed,
    frames::parser_resynchronises_after_garbage_and_a_truncated_frame,
    frames::all_three_header_kinds_are_accepted,
    frames::manual_mode_ignores_pm25,
    frames::an_open_door_stops_the_fan_under_a_flood_of_sensor_frames,
    frames::sensor_silence_raises_and_clears_the_pm_sensor_fault,
    frames::a_header_0x43_sensor_is_identified_and_streams_again,
    frames::a_sensor_swapped_while_running_is_noticed,
} }

crate::scenarios! { [meb1, mb5, vb4, za1] {
    particle_sensor::names_its_particle_sensor,
} }

mod sensor_line {
    crate::scenarios! { [mb5, vb4] {
        particle_sensor::reads_particles_through_the_sensor_line,
        particle_sensor::notices_a_dead_sensor_in_the_dark,
    } }
}

mod supply {
    crate::scenarios! { [meb1] {
        particle_sensor::powers_its_sensor_and_motor,
    } }
}

mod power {
    crate::scenarios! { [za1] {
        particle_sensor::powers_its_sensor,
    } }
}
