//! The scenarios of sim/cortexsim, run on the packed file of a board.
//!
//! Each run is for one board and starts only its scenarios: those of its test files,
//! without the ones that name another board (`mb5::...`, `mb5_...`) or that `ONLY` gives
//! to others.
use crate::{
    board::Board::{self, Mb3, Mb5, Meb1, Vb4, Za1},
    cargo::CargoOpts,
};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path, process::Command};

/// The test files of sim/cortexsim/tests and their boards.
const SUITES: &[(&str, &[Board])] = &[
    ("boot_attempt", &[Mb3]),
    ("buzzer", &[Mb3]),
    ("climate", &[Mb3]),
    ("curve", &[Mb3]),
    ("display", &[Mb3]),
    ("elite", &[Meb1]),
    ("events", &[Mb3]),
    ("fault_stop", &[Mb3]),
    ("filter", &[Mb3]),
    ("four_pro", &[Vb4]),
    ("functions", &Board::ALL),
    ("gestures", &[Mb3]),
    ("handoff", &[Mb3]),
    ("key_sampling", &[Mb3]),
    ("link", &[Mb3]),
    ("particles", &[Mb3]),
    ("products", &[Meb1, Mb5, Vb4, Za1]),
    ("restart", &Board::ALL),
    ("safety", &[Mb3]),
    ("settings_memory", &[Mb3]),
    ("smoke", &[Mb3]),
    ("supervisor_deadline", &[Mb3]),
    ("update", &[Mb3]),
];

/// Scenarios of a file for several boards that are not for all of them.
const ONLY: &[(&str, &str, &[Board])] = &[
    // The Elite takes the file itself, and the 3H's loader has a flag instead of a mark.
    ("restart", "hands_over_to_the_loader", &[Mb5, Vb4, Za1]),
    (
        "restart",
        "a_stop_during_the_hand_over_does_not_count",
        &[Mb3, Mb5, Vb4, Za1],
    ),
    (
        "restart",
        "the_3h_keeps_its_latched_motor_over_a_restart",
        &[Mb3],
    ),
    (
        "restart",
        "the_3h_watchdog_stands_still_with_its_core",
        &[Mb3],
    ),
    // The 3H drives its motor from an interrupt, not from the main loop.
    (
        "restart",
        "a_hang_stops_the_fan_within_200_ms",
        &[Meb1, Mb5, Vb4, Za1],
    ),
    (
        "restart",
        "no_step_comes_near_the_deadline",
        &[Meb1, Mb5, Vb4, Za1],
    ),
];

/// `cargo test` for these test files. Without `file` the scenarios run the program inside
/// the ELF.
pub fn command(board: Board, elf: &Path, file: Option<&Path>, suites: &[&str]) -> Result<Command> {
    let mut c = Command::new("cargo");
    c.current_dir(crate::cargo::root()?.join("../sim/cortexsim"))
        .args(["test", "--release", "--locked", "--no-fail-fast"]);
    // This crate has its own workspace and builds for the host.
    c.env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTFLAGS")
        .env_remove("SIM_FILE")
        .env("RUST_BACKTRACE", "0")
        .env("SIM_BOARD", board.id())
        .env("SIM_VERSION", env!("CARGO_PKG_VERSION"))
        .env("SIM_ELF", fs::canonicalize(elf)?);
    if let Some(file) = file {
        c.env("SIM_FILE", fs::canonicalize(file)?);
    }
    for suite in suites {
        c.args(["--test", suite]);
    }
    Ok(c)
}

/// The scenarios for a board in these test files.
pub fn scenarios(board: Board, elf: &Path, suites: &[&str]) -> Result<Vec<String>> {
    let out = command(board, elf, None, suites)?
        .args(["--", "--list", "--format", "terse"])
        .stderr(std::process::Stdio::inherit())
        .output()?;
    ensure!(out.status.success(), "the scenarios do not build");
    let mut names: Vec<_> = String::from_utf8(out.stdout)?
        .lines()
        .filter_map(|l| l.strip_suffix(": test"))
        .map(str::to_owned)
        .collect();
    for (suite, name, _) in ONLY.iter().filter(|o| suites.contains(&o.0)) {
        ensure!(
            names.iter().any(|n| n == name),
            "{suite} has no scenario {name}"
        );
    }
    names.retain(|name| is_for(board, name));
    Ok(names)
}

fn is_for(board: Board, name: &str) -> bool {
    if let Some((_, _, boards)) = ONLY.iter().find(|o| o.1 == name) {
        return boards.contains(&board);
    }
    let named = |b: &Board| {
        name.split("::").any(|part| {
            part.strip_prefix(b.id())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('_'))
        })
    };
    Board::ALL
        .iter()
        .find(|b| named(b))
        .is_none_or(|b| *b == board)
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
    board: Board,
    suite: Option<&str>,
    words: &[String],
    options: &[String],
    opts: CargoOpts,
) -> Result<()> {
    let suites: Vec<&str> = SUITES
        .iter()
        .filter(|s| s.1.contains(&board) && suite.is_none_or(|only| only == s.0))
        .map(|s| s.0)
        .collect();
    ensure!(
        !suites.is_empty(),
        "{} has no test file {}",
        board.id(),
        suite.unwrap_or_default()
    );
    let (elf, file) = crate::pack::build(board, None, opts)?;
    let mut names = scenarios(board, &elf, &suites)?;
    names.retain(|n| words.is_empty() || words.iter().any(|w| n.contains(w)));
    // Without a name the test programs would run everything.
    ensure!(!names.is_empty(), "no such scenario for {}", board.id());
    let out = command(board, &elf, Some(&file), &suites)?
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
            .filter(|p| p.extension().is_some_and(|e| e == "rs"))
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        files.sort();
        assert_eq!(files, SUITES.iter().map(|s| s.0).collect::<Vec<_>>());
    }

    #[test]
    fn a_scenario_that_names_a_board_is_for_that_board() {
        for name in ["mb5::starts", "family::mb5::starts", "mb5_starts"] {
            assert!(is_for(Mb5, name) && !is_for(Vb4, name), "{name}");
        }
        assert!(Board::ALL.iter().all(|b| is_for(*b, "starts")));
        assert!(is_for(Mb3, "the_3h_watchdog_stands_still_with_its_core"));
        assert!(!is_for(Za1, "the_3h_watchdog_stands_still_with_its_core"));
    }

    #[test]
    fn counts_what_ran_in_all_test_programs() {
        let output = "test a ... ok\n\ntest result: ok. 12 passed; 0 failed; 0 ignored\n\
            test result: ok. 3 passed; 0 failed; 0 ignored\n";
        assert_eq!(passed(output), 15);
    }
}
