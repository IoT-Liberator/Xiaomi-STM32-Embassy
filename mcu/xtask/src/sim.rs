//! The scenarios of sim/cortexsim, run on the packed file of a board.
//!
//! Each run is for one board and starts only its scenarios: those of its test files,
//! without the ones in the module of another board (`mb5::...`).
use crate::{
    board::Model::{self, Mb3, Mb5, Meb1, Vb4, Za1},
    cargo::CargoOpts,
};
use anyhow::{Context, Result, ensure};
use purifier_profiles::Target;
use std::{fs, path::Path, process::Command};

/// The test files of sim/cortexsim/tests, or directories with a `main.rs`, and their boards.
const SUITES: &[(&str, &[Model])] = &[
    ("boot_attempt", &[Mb3]),
    ("buzzer", &Model::ALL),
    ("climate", &[Mb3]),
    ("control_timing", &Model::ALL),
    ("curve", &Model::ALL),
    ("display", &Model::ALL),
    ("events", &[Mb3]),
    ("fault_stop", &Model::ALL),
    ("filter", &Model::ALL),
    ("functions", &Model::ALL),
    ("gestures", &[Mb3]),
    ("handoff", &[Mb3]),
    ("key_sampling", &[Mb3]),
    ("link", &Model::ALL),
    ("main_loop_timing", &[Meb1, Mb5, Vb4, Za1]),
    ("particles", &Model::ALL),
    ("restart", &Model::ALL),
    ("safety", &Model::ALL),
    ("sensor_bus", &Model::ALL),
    ("settings_memory", &[Mb3]),
    ("smoke", &[Mb3]),
    ("startup", &Model::ALL),
    ("supervisor_deadline", &Model::ALL),
    ("transfer_boot", &[Meb1, Mb5, Vb4, Za1]),
    ("update", &Model::ALL),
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
    // This crate has its own workspace and builds for the host.
    c.env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTFLAGS")
        .env_remove("SIM_FILE")
        .env("RUST_BACKTRACE", "0")
        .env("SIM_PRODUCT", board.id())
        .env("SIM_VERSION", env!("CARGO_PKG_VERSION"))
        .env("SIM_BUILD", crate::cargo::commit())
        .env("SIM_ELF", fs::canonicalize(elf)?);
    if let Some(file) = file {
        c.env("SIM_FILE", fs::canonicalize(file)?);
        c.env(
            format!("PEMU_{}_PACK", board.id().to_uppercase()),
            fs::canonicalize(file)?,
        );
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

/// In no module of another board.
pub(super) fn is_for(board: Model, name: &str) -> bool {
    Model::ALL
        .iter()
        .find(|b| name.split("::").any(|part| part == b.id()))
        .is_none_or(|b| *b == board.hardware().reference())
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
    let suites: Vec<&str> = match board {
        Target::Buffered(m) => SUITES
            .iter()
            .filter(|s| s.1.contains(&m.hardware().reference()))
            .map(|s| s.0)
            .collect(),
        Target::Polled(_) => vec!["segmented"],
    };
    let suites: Vec<_> = suites
        .into_iter()
        .filter(|s| suite.is_none_or(|only| only == *s))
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
        // Named separately because they have no OLED scenario table.
        let mut registered: Vec<_> = SUITES.iter().map(|s| s.0).collect();
        registered.extend(["segmented", "fan_humidifier", "particle_diagnostics"]);
        registered.sort_unstable();
        assert_eq!(files, registered);
    }

    #[test]
    fn a_scenario_in_the_module_of_a_board_is_for_that_board() {
        assert!(is_for(Mb5, "mb5::starts") && !is_for(Vb4, "mb5::starts"));
        assert!(Model::ALL.iter().all(|b| is_for(*b, "starts")));
    }

    #[test]
    fn counts_what_ran_in_all_test_programs() {
        let output = "test a ... ok\n\ntest result: ok. 12 passed; 0 failed; 0 ignored\n\
            test result: ok. 3 passed; 0 failed; 0 ignored\n";
        assert_eq!(passed(output), 15);
    }
}
