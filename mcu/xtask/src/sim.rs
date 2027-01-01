//! Run CortexSim scenarios against the selected firmware image.
//!
//! Select suites by the product's capabilities and boot contract. The simulator
//! supplies separate reference fixtures for the expected behaviour.
use crate::{board::BufferedModel, cargo::CargoOpts};
use anyhow::{Context, Result, ensure};
use miio_device::profile::Field;
use purifier_profiles::{
    SettingsMap, Target,
    boot::{Entry, Transfer},
    catalogue::{Controls, Inputs, Protocol, Storage, Ui},
};
use std::{fs, path::Path, process::Command};

#[derive(Clone, Copy)]
enum Scope {
    Oled,
    BufferedRuntime,
    RegisterRuntime,
    PeriodicClimate,
    CalledSlot,
    ResetEntry,
    TouchAndRear,
    FullRecords,
}

impl Scope {
    fn applies(self, target: Target) -> bool {
        let product = target.product();
        match self {
            Self::Oled => matches!(product.ui, Ui::Oled(_)),
            Self::BufferedRuntime => matches!(target, Target::Buffered(_)),
            Self::RegisterRuntime => matches!(target, Target::Polled(_)),
            // This fixture injects SHT3x periodic data through a native slot
            // and queries the host at 3:8 and 3:7. The sensor_bus suite
            // exercises the other conversions and the shared recovery cases.
            Self::PeriodicClimate => {
                Self::CalledSlot.applies(target)
                    && matches!(
                        product.board.climate_sensor(),
                        Some(purifier_profiles::sensors::ClimateSensor::Sht3x(_))
                    )
                    && matches!(product.protocol, Protocol::Properties(profile)
                        if profile.field((3, 8)) == Some(Field::Temperature)
                            && profile.field((3, 7)) == Some(Field::Humidity))
            }
            Self::CalledSlot => {
                product.loader.transfer() == Transfer::Slot
                    && product
                        .loader
                        .handoff()
                        .is_some_and(|(entry, _)| entry == Entry::Call)
            }
            Self::ResetEntry => product
                .loader
                .handoff()
                .is_some_and(|(entry, _)| entry == Entry::Reset),
            Self::TouchAndRear => {
                matches!(product.inputs, Inputs::Panel(Controls::TouchAndRear))
            }
            Self::FullRecords => {
                matches!(product.storage, Storage::Records(SettingsMap::FullRecords))
            }
        }
    }
}

/// A suite's fixture requirements. Within a suite, physical register and
/// sensor fixtures can further restrict cases to the assemblies they model.
const SUITES: &[(&str, Scope)] = &[
    ("boot_attempt", Scope::CalledSlot),
    ("buzzer", Scope::BufferedRuntime),
    ("climate", Scope::PeriodicClimate),
    ("control_timing", Scope::BufferedRuntime),
    ("curve", Scope::BufferedRuntime),
    ("display", Scope::Oled),
    ("events", Scope::BufferedRuntime),
    ("fault_stop", Scope::BufferedRuntime),
    ("filter", Scope::BufferedRuntime),
    ("functions", Scope::BufferedRuntime),
    ("gestures", Scope::TouchAndRear),
    ("handoff", Scope::CalledSlot),
    ("key_sampling", Scope::TouchAndRear),
    ("link", Scope::BufferedRuntime),
    ("main_loop_timing", Scope::BufferedRuntime),
    ("particles", Scope::BufferedRuntime),
    ("restart", Scope::BufferedRuntime),
    ("safety", Scope::BufferedRuntime),
    ("segmented", Scope::RegisterRuntime),
    ("sensor_bus", Scope::BufferedRuntime),
    ("settings_memory", Scope::FullRecords),
    ("smoke", Scope::CalledSlot),
    ("startup", Scope::BufferedRuntime),
    ("supervisor_deadline", Scope::BufferedRuntime),
    ("transfer_boot", Scope::ResetEntry),
    ("update", Scope::BufferedRuntime),
];

/// `cargo test` for these test files. Without `file` the scenarios run the program inside
/// the ELF.
pub fn command(
    board: Target,
    elf: &Path,
    file: Option<&Path>,
    suites: &[&str],
    opts: CargoOpts,
) -> Result<Command> {
    let mut c = Command::new("cargo");
    c.current_dir(crate::cargo::root()?.join("../sim/cortexsim"))
        .args(["test", "--release", "--locked", "--no-fail-fast"]);
    if opts.offline {
        c.arg("--offline");
    }
    // Only the fault runner may select an unsealed program. Clear both
    // input paths before binding this run's product and artifacts.
    let prefix = format!("PEMU_{}", board.id().to_uppercase());
    c.env_remove("PEMU_DEFECT_TREE")
        .env_remove(format!("{prefix}_ELF"))
        .env_remove(format!("{prefix}_PACK"))
        .env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTFLAGS")
        .env_remove("SIM_FILE")
        .env("RUST_BACKTRACE", "0")
        .env("SIM_PRODUCT", board.id())
        .env("SIM_VERSION", env!("CARGO_PKG_VERSION"))
        .env("SIM_BUILD", crate::cargo::commit())
        .env("SIM_ELF", fs::canonicalize(elf)?);
    if let Some(file) = file {
        let native = fs::canonicalize(file)?;
        c.env("SIM_FILE", &native)
            .env(format!("{prefix}_PACK"), native);
    }
    for suite in suites {
        c.args(["--test", suite]);
    }
    Ok(c)
}

/// The scenarios for a board in these test files.
pub fn scenarios(
    board: Target,
    elf: &Path,
    suites: &[&str],
    opts: CargoOpts,
) -> Result<Vec<String>> {
    let out = command(board, elf, None, suites, opts)?
        .args(["--", "--list", "--format", "terse"])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    ensure!(out.status.success(), "the scenarios do not build");
    let mut names: Vec<_> = String::from_utf8(out.stdout)?
        .lines()
        .filter_map(|l| l.strip_suffix(": test"))
        .map(str::to_owned)
        .collect();
    names.retain(|name| match board {
        Target::Buffered(model) => is_for(model, name),
        Target::Polled(_) => name.split("::").any(|part| part == board.id()),
    });
    Ok(names)
}

/// Module names refer to the product under test. Two products may share a PCB
/// without sharing protocol or calibration expectations.
pub(super) fn is_for(board: BufferedModel, name: &str) -> bool {
    BufferedModel::all()
        .find(|b| name.split("::").any(|part| part == b.id()))
        .is_none_or(|b| b == board)
}

/// How many scenarios passed, from the summaries of the test programs.
fn passed(output: &str) -> usize {
    output
        .lines()
        .filter_map(|l| l.strip_prefix("test result: ok. ")?.split_once(" passed"))
        .filter_map(|(n, _)| n.parse::<usize>().ok())
        .sum()
}

pub fn run(
    target: Target,
    suite: Option<&str>,
    words: &[String],
    options: &[String],
    opts: CargoOpts,
) -> Result<()> {
    let board = target;
    let suites: Vec<_> = SUITES
        .iter()
        .filter(|(name, scope)| scope.applies(board) && suite.is_none_or(|only| only == *name))
        .map(|(name, _)| *name)
        .collect();
    ensure!(
        !suites.is_empty(),
        "{} has no test file {}",
        board.id(),
        suite.unwrap_or_default()
    );
    let (elf, file) = crate::pack::pack(target, None, opts)?;
    let mut names = scenarios(board, &elf, &suites, opts)?;
    names.retain(|n| words.is_empty() || words.iter().any(|w| n.contains(w)));
    // Without a name the test programs would run everything.
    ensure!(!names.is_empty(), "no such scenario for {}", board.id());
    let out = command(board, &elf, Some(&file), &suites, opts)?
        .args(["--", "--exact"])
        .args(&names)
        .args(options)
        .stderr(std::process::Stdio::inherit())
        .output()
        .context("run the CortexSim scenarios")?;
    let text = String::from_utf8_lossy(&out.stdout);
    print!("{text}");
    ensure!(out.status.success(), "{} simulation failed", board.id());
    let ran = passed(&text);
    ensure!(
        ran == names.len(),
        "{ran} of {} scenarios ran for {}",
        names.len(),
        board.id()
    );
    println!("{}: {ran} scenarios passed", board.id());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const MB5: purifier_profiles::BufferedModel = purifier_profiles::Model::Mb5.expect_buffered();
    const VB4: purifier_profiles::BufferedModel = purifier_profiles::Model::Vb4.expect_buffered();

    #[test]
    fn native_scenario_cannot_inherit_a_fault_fixture() {
        let board = "mb4a".parse().unwrap();
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let opts = CargoOpts {
            offline: true,
            locked: true,
        };
        let run = command(board, &file, Some(&file), &["segmented"], opts).unwrap();
        for key in ["PEMU_DEFECT_TREE", "PEMU_MB4A_ELF"] {
            assert_eq!(
                run.get_envs().find(|(k, _)| *k == key).map(|(_, v)| v),
                Some(None),
                "{key} must be removed even when the parent process exports it"
            );
        }
        let expected = fs::canonicalize(file).unwrap();
        for key in ["SIM_FILE", "PEMU_MB4A_PACK"] {
            assert!(
                run.get_envs()
                    .any(|(k, v)| k == key && v == Some(expected.as_os_str()))
            );
        }
    }

    #[test]
    fn every_test_file_has_its_boards() {
        let dir = crate::cargo::root().unwrap().join("../sim/cortexsim/tests");
        let mut files: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "rs") || p.join("main.rs").exists())
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        files.sort();
        // The loader, radio and probe suites run outside the single-firmware pass.
        let mut registered: Vec<_> = SUITES.iter().map(|s| s.0).collect();
        registered.extend([
            "cosim_server",
            "cosim_update",
            "fan_humidifier",
            "particle_diagnostics",
            "vb4_loader",
        ]);
        registered.sort_unstable();
        assert_eq!(files, registered);
    }

    #[test]
    fn a_scenario_in_the_module_of_a_board_is_for_that_board() {
        assert!(is_for(MB5, "mb5::starts") && !is_for(VB4, "mb5::starts"));
        assert!(BufferedModel::all().all(|b| is_for(b, "starts")));
    }

    #[test]
    fn runtime_and_entry_fixtures_follow_their_own_contracts() {
        let cases = [
            ("mb3", [true, true, false, false]),
            ("meb1", [true, false, true, false]),
            ("mb5", [true, false, true, false]),
            ("vb4", [true, false, true, false]),
            ("za1", [true, false, true, false]),
            ("mb4", [false, false, false, true]),
            ("mb4a", [false, false, false, true]),
            ("rmb1", [false, false, false, true]),
        ];
        let scopes = [
            Scope::BufferedRuntime,
            Scope::CalledSlot,
            Scope::ResetEntry,
            Scope::RegisterRuntime,
        ];
        for (id, expected) in cases {
            let target = id.parse().unwrap();
            assert_eq!(scopes.map(|scope| scope.applies(target)), expected, "{id}");
        }
    }

    #[test]
    fn periodic_climate_uses_the_slot_fixture_and_both_sensor_properties() {
        let eligible: Vec<_> = Target::all()
            .filter(|&target| Scope::PeriodicClimate.applies(target))
            .map(Target::id)
            .collect();
        assert_eq!(eligible, ["mb3"]);
    }

    #[test]
    fn counts_what_ran_in_all_test_programs() {
        let output = "test a ... ok\n\ntest result: ok. 12 passed; 0 failed; 0 ignored\n\
            test result: ok. 3 passed; 0 failed; 0 ignored\n";
        assert_eq!(passed(output), 15);
    }
}
