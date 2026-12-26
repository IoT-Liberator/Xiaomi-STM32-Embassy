//! The Elite, 4, 4 Pro and Smartmi (`meb1`, `mb5`, `vb4`, `za1`): what each of them has to do,
//! tried on the packed file of the board. The list below says which scenario is for which
//! board. A scenario gets the id of its board and is named after it, as in `mb5::...`.
//!
//! `cargo xtask sim --board meb1` runs those of one board.

#[path = "../harness/mod.rs"]
mod harness;

mod doors_and_charging;
mod filter_tag;
mod panel_and_lights;
mod particle_sensor;
mod speeds;
mod start_and_link;

/// These scenarios for the board whose module this is in.
macro_rules! scenarios {
    ($id:literal: $($subject:ident::$name:ident,)*) => {$(
        #[test]
        fn $name() {
            crate::$subject::$name($id);
        }
    )*};
}

macro_rules! for_each_board {
    ($id:literal) => {
        scenarios! { $id:
            start_and_link::starts_answers_the_host_and_drives_its_fan,
            start_and_link::reads_its_sensors_and_keeps_its_settings,
            start_and_link::restores_its_settings_and_preserves_a_foreign_image,
            start_and_link::starts_with_saved_power_and_stops_for_an_update,
            start_and_link::runs_with_every_device_live,
            start_and_link::describes_its_program,
            particle_sensor::names_its_particle_sensor,
            speeds::auto_steps_are_those_of_the_original,
            panel_and_lights::sends_our_companion_no_restore_when_two_keys_are_held,
            panel_and_lights::shows_the_pictures_of_the_model,
            panel_and_lights::a_local_power_cycle_clears_the_motor_latch,
        }
    };
}

macro_rules! for_the_4_and_4_pro {
    ($id:literal) => {
        scenarios! { $id:
            start_and_link::answers_band_country_timer_and_areas,
            particle_sensor::reads_particles_through_the_sensor_line,
            particle_sensor::notices_a_dead_sensor_in_the_dark,
            filter_tag::needs_a_tag_for_the_top_favorite,
            filter_tag::needs_a_readable_tag_above_600,
            filter_tag::describes_its_filter,
            filter_tag::counts_the_filter_on_its_tag,
            filter_tag::leaves_a_silent_tag_alone,
            filter_tag::resets_a_hanging_reader,
            speeds::keeps_an_unknown_favorite_word,
            speeds::runs_at_a_favorite_speed,
            doors_and_charging::stops_charging_at_an_open_door,
            doors_and_charging::stays_off_after_an_open_door,
            panel_and_lights::resets_the_network_of_an_original_host,
            panel_and_lights::shows_the_air_in_two_lights,
            panel_and_lights::restarts_a_stalled_fan_only_from_the_panel,
        }
    };
}

mod meb1 {
    for_each_board!("meb1");
    scenarios! { "meb1":
        particle_sensor::powers_its_sensor_and_motor,
        doors_and_charging::stops_charging_at_an_open_door,
        doors_and_charging::keeps_its_plasma_out_of_sleep,
        panel_and_lights::shows_the_air_and_lights_its_keys,
    }
}

mod mb5 {
    for_each_board!("mb5");
    for_the_4_and_4_pro!("mb5");
}

mod vb4 {
    for_each_board!("vb4");
    for_the_4_and_4_pro!("vb4");
}

mod za1 {
    for_each_board!("za1");
    scenarios! { "za1":
        particle_sensor::powers_its_sensor,
        panel_and_lights::shows_the_air_and_lights_its_keys,
    }
}
