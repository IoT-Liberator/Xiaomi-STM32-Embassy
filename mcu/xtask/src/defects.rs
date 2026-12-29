//! Deliberate defects the scenarios must notice. Each is a patch in
//! sim/cortexsim/defects. It goes into a copy of the sources, the copy is
//! built with the ordinary command, and the scenarios the patch names must
//! fail with the message it names. The firmware sources know nothing of it.
mod patch_file;
pub mod segmented;
mod working_copy;

use crate::{
    board::Board,
    cargo::{self, CargoOpts},
    sim,
};
use anyhow::{Context, Result, bail, ensure};
use patch_file::{load, select};
use std::{path::Path, process::Output};
use working_copy::{build, copy, patch};

pub fn run(only: Option<&str>, shard: Option<&str>, opts: CargoOpts) -> Result<()> {
    let root = cargo::root()?;
    let repository = root.parent().context("repository")?;
    let dir = repository.join("sim/cortexsim/defects");
    let all = load(&dir)?;
    let selected = select(&all, only, shard)?;
    // Not below `mcu`: Cargo would add its configuration to the copy's own.
    let tree = repository.join("sim/cortexsim/target/defects");
    // Separate working trees let local shards build different mutations at once.
    let tree = match shard {
        Some(part) => tree.with_file_name(format!("defects-{}", part.replace('/', "-"))),
        None => tree,
    };
    copy(repository, &tree, &["mcu"])?;
    // Suites whose judging scenarios were found to pass without a defect.
    let mut passed: Vec<(Board, &str)> = Vec::new();
    // Every one runs, so one wrong verdict does not hide the next.
    let mut wrong: Vec<String> = Vec::new();
    for defect in &selected {
        let suite = defect.suite.as_str();
        if !passed.contains(&(defect.board, suite)) {
            // All that the defects of this suite name, in one run.
            let judges: Vec<&str> = selected
                .iter()
                .filter(|d| (d.board, d.suite.as_str()) == (defect.board, suite))
                .flat_map(|d| d.scenarios())
                .collect();
            let elf = build(&tree, defect.board, opts)?;
            let known = sim::scenarios(
                purifier_models::Target::Oled(defect.board),
                &elf,
                &[suite],
                opts,
            )?;
            for name in &judges {
                ensure!(
                    known.iter().any(|k| k == name),
                    "{suite} has no scenario {name} for {}",
                    defect.board.id()
                );
            }
            let out = judge(defect.board, &elf, suite, judges, opts)?;
            if !out.status.success() {
                print!("{}", String::from_utf8_lossy(&out.stdout));
                bail!("{suite} fails without a defect: it cannot judge one");
            }
            passed.push((defect.board, suite));
        }
        let file = dir.join(format!("{}.patch", defect.name));
        patch(&tree, &file, false)?;
        let result = build(&tree, defect.board, opts)
            .and_then(|elf| judge(defect.board, &elf, suite, defect.scenarios(), opts));
        patch(&tree, &file, true)?;
        let out = result.with_context(|| defect.name.clone())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let verdict = if out.status.success() {
            Err(anyhow::anyhow!("no scenario failed"))
        } else {
            verify(&text, &defect.fails)
        };
        let case = format!("{} {}", defect.board.id(), defect.name);
        match verdict {
            Ok(()) => println!("{case} noticed"),
            Err(e) => {
                println!("{case} NOT noticed: {e:#}\n{text}");
                println!("{}", String::from_utf8_lossy(&out.stderr));
                wrong.push(case);
            }
        }
    }
    if !wrong.is_empty() {
        bail!("not noticed, or for another reason: {}", wrong.join(", "));
    }
    Ok(())
}

/// Run these scenarios only. The others say nothing about the defect, and every one
/// runs on the packed file of its board anyway.
fn judge<'a>(
    board: Board,
    elf: &Path,
    suite: &str,
    names: impl IntoIterator<Item = &'a str>,
    opts: CargoOpts,
) -> Result<Output> {
    Ok(sim::command(
        purifier_models::Target::Oled(board),
        elf,
        None,
        &[suite],
        opts,
    )?
    .args(["--", "--exact"])
    .args(names)
    .output()?)
}

/// Every named scenario failed, with the message that shows it failed for the reason the defect
/// gives it.
fn verify(output: &str, expected: &[(String, String)]) -> Result<()> {
    let failed: Vec<&str> = output
        .lines()
        .filter_map(|l| l.strip_prefix("test ")?.strip_suffix(" ... FAILED"))
        .collect();
    for (scenario, message) in expected {
        let name = failed
            .iter()
            .find(|f| *f == scenario)
            .with_context(|| format!("scenario {scenario} did not fail"))?;
        let (_, report) = output
            .split_once(&format!("---- {name} stdout ----\n"))
            .with_context(|| format!("no report for {name}"))?;
        let report = report.split("\n---- ").next().unwrap_or(report);
        let report = report.split("\nfailures:\n").next().unwrap_or(report);
        if !report.contains(message) {
            bail!("{scenario} failed for another reason: {report}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTPUT: &str = "\nrunning 3 tests\ntest door_open ... FAILED\ntest other ... ok\n\
        test mb5::stall ... FAILED\n\nfailures:\n\n---- door_open stdout ----\n\n\
        thread panicked:\ndoor: clock still running\n\n---- mb5::stall stdout ----\n\n\
        thread panicked:\nstall: stopped\n\n\nfailures:\n    door_open\n    mb5::stall\n";

    fn fails(scenario: &str, message: &str) -> [(String, String); 1] {
        [(scenario.to_owned(), message.to_owned())]
    }

    #[test]
    fn a_scenario_counts_only_with_its_own_message() {
        assert!(verify(OUTPUT, &fails("door_open", "door: clock")).is_ok());
        assert!(verify(OUTPUT, &fails("mb5::stall", "stall: stopped")).is_ok());
        assert!(verify(OUTPUT, &fails("door_open", "stall: stopped")).is_err());
        assert!(verify(OUTPUT, &fails("Door Open", "door: clock")).is_err());
        assert!(verify(OUTPUT, &fails("other", "")).is_err());
        assert!(verify(OUTPUT, &fails("missing", "")).is_err());
    }
}
