//! One list of functions for all five models: the table in model_expectations.md.
//! `cargo xtask sim --board X` tries every row on the packed file of X. A
//! function the table promises must work. One it leaves out must have a reason
//! there, and must really be missing, so that neither side falls behind.

#[path = "../harness/mod.rs"]
mod harness;

mod curve;
mod keys_and_sound;
mod outputs;
mod service_91;
mod settings_and_readings;
mod unit;
mod update_and_recovery;

use harness::{image, profile};
use purifier_profiles::BufferedModel;

const TABLE: &str = include_str!("model_expectations.md");

/// Tries a function: whether it works on the board of this run.
type Check = fn() -> bool;

/// Each row of the table and what tries it.
const CHECKS: &[(&str, Check)] = &[
    (
        "Settings: power, mode, favorite, lock, sound, brightness",
        settings_and_readings::settings,
    ),
    (
        "PM2.5, temperature, humidity",
        settings_and_readings::particles_and_climate,
    ),
    ("Motor speed", settings_and_readings::motor_speed),
    (
        "Filter life and hours",
        settings_and_readings::filter_life_and_hours,
    ),
    (
        "Used filter hours, set and reset by the host",
        settings_and_readings::used_filter_hours,
    ),
    (
        "Cleaned air and mean PM2.5",
        settings_and_readings::cleaned_air_and_mean_pm25,
    ),
    (
        "Model line on request, in every state",
        service_91::model_line,
    ),
    ("`91:2` capabilities", service_91::capabilities),
    (
        "`91:3` sensor fault, raised and cleared",
        service_91::sensor_fault,
    ),
    ("`91:3` storage fault", service_91::storage_fault),
    ("`91:4` running program", service_91::running_program),
    ("`91:5` version and build", service_91::version_and_build),
    ("`91:6` controller ID", service_91::controller_id),
    (
        "`91:7` cause of the last start",
        service_91::cause_of_the_last_start,
    ),
    (
        "`91:7` where the last run stopped",
        service_91::where_the_last_run_stopped,
    ),
    ("`91:10`, `91:11` PM1.0 and PM10", service_91::pm1_and_pm10),
    (
        "`91:12` fan of the particle sensor",
        service_91::fan_of_the_particle_sensor,
    ),
    (
        "`91:13` serial number of the particle sensor",
        service_91::serial_number_of_the_particle_sensor,
    ),
    (
        "`91:14` kind of particle sensor",
        service_91::kind_of_particle_sensor,
    ),
    ("`91:15` fresh H44 index", service_91::fresh_h44_index),
    (
        "`91:16`, `91:17` local TVOC with the default sensor fixture",
        service_91::local_tvoc,
    ),
    (
        "`91:20` pairing code on the display",
        service_91::pairing_code,
    ),
    (
        "`91:20` time left of a pairing window",
        service_91::time_left_to_pair,
    ),
    (
        "`91:21` identify on the display",
        service_91::identify_on_the_display,
    ),
    (
        "`91:21` identify with a sound",
        service_91::identify_with_a_sound,
    ),
    ("`91:30` curve state", curve::curve_state),
    (
        "Sleep defaults to the minimum",
        curve::sleep_defaults_to_the_minimum,
    ),
    ("`91:31` curve with its gamma", curve::curve_with_its_gamma),
    (
        "Coarse particles hold the curve up",
        curve::coarse_particles_hold_it_up,
    ),
    (
        "`91:33` settings on a condition",
        service_91::settings_on_a_condition,
    ),
    ("Ionizer, on Elite its plasma stage", outputs::ionizer),
    ("UV lamp", outputs::uv_lamp),
    (
        "Light for the air quality",
        outputs::light_for_the_air_quality,
    ),
    ("Light behind the keys", outputs::light_behind_the_keys),
    ("Sound for a key", keys_and_sound::sound_for_a_key),
    (
        "A change at a key reported to the host",
        keys_and_sound::change_at_a_key_reported,
    ),
    (
        "Two keys held: pairing with our companion, factory reset at 15 s",
        keys_and_sound::two_keys_held,
    ),
    (
        "Update of the controller at the request of the host",
        update_and_recovery::update_at_the_request_of_the_host,
    ),
    (
        "Free a blocked sensor bus, running and at the start",
        update_and_recovery::free_a_blocked_sensor_bus,
    ),
    (
        "Start again after a hang",
        update_and_recovery::start_again_after_a_hang,
    ),
];

/// The rows of the table: function, and its cell for each model.
fn rows() -> Vec<(String, Vec<String>)> {
    let mut rows: Vec<_> = TABLE
        .lines()
        .filter(|l| l.starts_with('|'))
        .map(|l| {
            let mut cells = l.trim_matches('|').split('|').map(|c| c.trim().to_owned());
            (cells.next().unwrap(), cells.collect::<Vec<_>>())
        })
        .collect();
    let head = rows.remove(0);
    assert_eq!(
        head.1,
        BufferedModel::all()
            .map(|model| profile::product(model).column)
            .collect::<Vec<_>>()
    );
    rows.remove(0);
    rows
}

/// The table and the list above name the same functions, and every gap has a
/// reason below the table.
#[test]
fn the_table_is_complete() {
    let rows = rows();
    let named: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    let tried: Vec<&str> = CHECKS.iter().map(|c| c.0).collect();
    assert_eq!(named, tried);
    for (function, cells) in &rows {
        assert_eq!(cells.len(), BufferedModel::all().count(), "{function}");
        for cell in cells.iter().filter(|c| *c != "yes") {
            assert!(
                cell.len() == 1 && TABLE.contains(&format!("\n- **{cell}** ")),
                "{function}: no reason {cell:?}"
            );
        }
    }
}

#[test]
fn every_function_is_as_the_table_says() {
    let model = image::selected_model().id();
    // model_expectations.md follows the build order defined in purifier-profiles.
    let column = BufferedModel::all().position(|m| m.id() == model).unwrap();
    // Independent boards: one thread each.
    let results: Vec<_> = std::thread::scope(|scope| {
        let running: Vec<_> = CHECKS
            .iter()
            .map(|(name, check)| (name, scope.spawn(check)))
            .collect();
        running
            .into_iter()
            .map(|(name, t)| (*name, t.join()))
            .collect()
    });
    let mut wrong = Vec::new();
    for ((name, result), (_, cells)) in results.into_iter().zip(rows()) {
        let promised = cells[column] == "yes";
        match result {
            Ok(works) if works == promised => {}
            Ok(works) => wrong.push(format!(
                "{name}: the table says {:?}, tried: {works:?}",
                cells[column]
            )),
            Err(_) => wrong.push(format!("{name}: failed, see above")),
        }
    }
    assert!(wrong.is_empty(), "{model}:\n{}", wrong.join("\n"));
}

/// Judge the bus mutation on its own, without running the unrelated table rows.
#[test]
fn the_controller_frees_a_blocked_bus_at_start_and_while_running() {
    assert!(
        update_and_recovery::free_a_blocked_sensor_bus(),
        "sensor bus not recovered"
    );
}
