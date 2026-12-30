//! Deliberate defects the scenarios must notice. Each is a patch in
//! sim/cortexsim/defects. It goes into a copy of the sources, the copy is
//! built with the ordinary command, and the scenarios the patch names must
//! fail with the message it names. The firmware sources know nothing of it.
mod patch_file;
mod working_copy;

use crate::{
    board::Target,
    cargo::{self, CargoOpts},
    sim,
};
use anyhow::{Context, Result, bail, ensure};
use patch_file::{Defect, load, select};
use std::{path::Path, process::Output};
use working_copy::{build, copy, patch};

pub fn run(
    segmented: bool,
    only: Option<&str>,
    shard: Option<&str>,
    opts: CargoOpts,
) -> Result<()> {
    let root = cargo::root()?;
    let repository = root.parent().context("repository")?;
    let dir = repository.join("sim/cortexsim/defects");
    let all: Vec<_> = load(&dir)?
        .into_iter()
        .filter(|case| matches!(case.board, Target::Segments(_)) == segmented)
        .collect();
    let selected = select(&all, only, shard)?;
    // Not below `mcu`: Cargo would add its configuration to the copy's own.
    let family = if segmented {
        "defects-segments"
    } else {
        "defects"
    };
    let tree = repository.join("sim/cortexsim/target").join(family);
    // Separate working trees let local shards build different mutations at once.
    let tree = match shard {
        Some(part) => tree.with_file_name(format!("{family}-{}", part.replace('/', "-"))),
        None => tree,
    };
    copy(repository, &tree, &["mcu"])?;
    let mut wrong = Vec::new();
    for cases in selected.chunk_by(|a, b| a.board == b.board) {
        check_baseline(&tree, cases, opts)?;
        for defect in cases {
            let file = dir.join(format!("{}.patch", defect.name));
            let case = format!("{} {}", defect.board.id(), defect.name);
            if noticed(&tree, &file, defect, opts)? {
                println!("{case} noticed");
            } else {
                // A wrong verdict does not hide the next defect.
                wrong.push(case);
            }
        }
    }
    if !wrong.is_empty() {
        bail!("not noticed, or for another reason: {}", wrong.join(", "));
    }
    Ok(())
}

/// Check every selected witness on the unmodified ELF before the first
/// patch to this profile. One build is enough for all its suites.
fn check_baseline(tree: &Path, cases: &[&Defect], opts: CargoOpts) -> Result<()> {
    let board = cases[0].board;
    let elf = build(tree, board, opts)?;
    for group in cases.chunk_by(|a, b| a.suite == b.suite) {
        let suite = group[0].suite.as_str();
        let known = sim::scenarios(board, &elf, &[suite], opts)?;
        let mut names: Vec<_> = group.iter().flat_map(|d| d.scenarios()).collect();
        names.sort_unstable();
        names.dedup();
        for name in &names {
            ensure!(
                known.iter().any(|k| k == name),
                "{suite} has no scenario {name} for {}",
                board.id()
            );
        }
        let out = judge(board, &elf, suite, names, opts)?;
        if !out.status.success() {
            print!("{}", String::from_utf8_lossy(&out.stdout));
            eprint!("{}", String::from_utf8_lossy(&out.stderr));
            bail!("{suite} fails without a defect: it cannot judge one");
        }
    }
    Ok(())
}

fn noticed(tree: &Path, file: &Path, defect: &Defect, opts: CargoOpts) -> Result<bool> {
    patch(tree, file, false)?;
    let result = build(tree, defect.board, opts)
        .and_then(|elf| judge(defect.board, &elf, &defect.suite, defect.scenarios(), opts));
    patch(tree, file, true)?;
    let out = result.with_context(|| defect.name.clone())?;
    let text = String::from_utf8_lossy(&out.stdout);
    let verdict = if out.status.success() {
        Err(anyhow::anyhow!("no scenario failed"))
    } else {
        verify(&text, &defect.fails)
    };

    if let Err(e) = verdict {
        println!(
            "{} {} NOT noticed: {e:#}\n{text}",
            defect.board.id(),
            defect.name
        );
        eprint!("{}", String::from_utf8_lossy(&out.stderr));
        return Ok(false);
    }
    Ok(true)
}

/// Run these scenarios only. The others say nothing about the defect, and every one
/// runs on the packed file of its board anyway.
fn judge<'a>(
    board: Target,
    elf: &Path,
    suite: &str,
    names: impl IntoIterator<Item = &'a str>,
    opts: CargoOpts,
) -> Result<Output> {
    let mut command = sim::command(board, elf, None, &[suite], opts)?;
    // Packed Cortex-M0 tests allow an ELF only in a deliberate-defect tree.
    if let Target::Segments(_) = board {
        command
            .env("PEMU_DEFECT_TREE", "1")
            .env(format!("PEMU_{}_ELF", board.id().to_uppercase()), elf);
    }
    Ok(command.args(["--", "--exact"]).args(names).output()?)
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
