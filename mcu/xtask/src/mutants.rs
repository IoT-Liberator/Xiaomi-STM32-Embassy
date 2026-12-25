//! Deliberate defects the scenarios must notice. Each is a patch in
//! sim/cortexsim/mutants. It goes into a copy of the sources, the copy is
//! built with the ordinary command, and the scenarios the patch names must
//! fail with the message it names. The firmware sources know nothing of it.
use crate::{
    board::Board,
    cargo::{self, CargoOpts},
    pack::DEFECT,
    sim,
};
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// A patch and what its header says.
#[derive(Debug, PartialEq, Eq)]
struct Mutant {
    name: String,
    board: Board,
    /// The test file of sim/cortexsim.
    suite: String,
    /// Scenario and the start of its failure message.
    fails: Vec<(String, String)>,
}

fn parse(name: &str, patch: &str) -> Result<Mutant> {
    let mut mutant = Mutant {
        name: name.to_owned(),
        board: Board::Mb3,
        suite: String::new(),
        fails: Vec::new(),
    };
    for line in patch.lines().take_while(|l| !l.starts_with("--- ")) {
        if let Some(board) = line.strip_prefix("Board: ") {
            mutant.board = Board::from_str(board, false)
                .map_err(|e| anyhow::anyhow!("{name}: board {board}: {e}"))?;
        } else if let Some(suite) = line.strip_prefix("Suite: ") {
            suite.clone_into(&mut mutant.suite);
        } else if let Some(fails) = line.strip_prefix("Fails: ") {
            let (scenario, message) = fails
                .split_once(": ")
                .with_context(|| format!("{name}: expected `scenario: message`, not {fails}"))?;
            mutant.fails.push((scenario.to_owned(), message.to_owned()));
        }
    }
    ensure!(!mutant.suite.is_empty(), "{name} names no suite");
    ensure!(!mutant.fails.is_empty(), "{name} names no scenario");
    Ok(mutant)
}

/// Those named, or one of several equal parts of all.
fn select<'a>(
    all: &'a [Mutant],
    only: Option<&str>,
    shard: Option<&str>,
) -> Result<Vec<&'a Mutant>> {
    if let Some(names) = only {
        return names
            .split(',')
            .map(|name| {
                all.iter()
                    .find(|m| m.name == name)
                    .with_context(|| format!("no patch for {name}"))
            })
            .collect();
    }
    let Some(shard) = shard else {
        return Ok(all.iter().collect());
    };
    let (index, count) = shard
        .split_once('/')
        .context("expected a part such as 1/4")?;
    let (index, count) = (index.parse::<usize>()?, count.parse::<usize>()?);
    ensure!(
        (1..=count).contains(&index) && count <= all.len(),
        "invalid part {shard} of {}",
        all.len()
    );
    Ok(
        all[all.len() * (index - 1) / count..all.len() * index / count]
            .iter()
            .collect(),
    )
}

fn patch(tree: &Path, patch: &Path, reverse: bool) -> Result<()> {
    let mut c = Command::new("patch");
    c.current_dir(tree).args([
        "-p1",
        "--force",
        "--fuzz=0",
        "--no-backup-if-mismatch",
        "-i",
    ]);
    c.arg(patch);
    if reverse {
        c.arg("--reverse");
    }
    let out = c.output().context("run patch")?;
    ensure!(
        out.status.success(),
        "{} does not apply:\n{}",
        patch.display(),
        String::from_utf8_lossy(&out.stdout)
    );
    Ok(())
}

/// Bring the copy up to date with the tracked sources. A file that is the same
/// keeps its time, so that Cargo reuses the last build of the copy.
fn copy(repository: &Path, to: &Path) -> Result<()> {
    let list = Command::new("git")
        .current_dir(repository)
        .args(["ls-files", "-z", "mcu"])
        .output()
        .context("list the sources")?;
    ensure!(list.status.success(), "the sources are not in Git");
    let mut wanted = Vec::new();
    for name in String::from_utf8(list.stdout)?
        .split('\0')
        .filter(|n| !n.is_empty())
    {
        let (from, into) = (repository.join(name), to.join(name));
        // Removed and not committed yet.
        let Ok(data) = fs::read(&from) else { continue };
        if fs::read(&into).ok().as_deref() != Some(&data) {
            fs::create_dir_all(into.parent().context("no parent")?)?;
            fs::write(&into, data)?;
        }
        wanted.push(into);
    }
    prune(&to.join("mcu"), &wanted)?;
    fs::write(to.join("mcu").join(DEFECT), "")?;
    Ok(())
}

/// Remove what the sources no longer have, beside the builds.
fn prune(dir: &Path, wanted: &[PathBuf]) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                prune(&path, wanted)?;
            }
        } else if !wanted.contains(&path) {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

fn build(copy: &Path, board: Board, opts: CargoOpts) -> Result<PathBuf> {
    let mut c = Command::new("cargo");
    c.current_dir(copy.join("mcu"))
        .args(["xtask", "build", "--board", board.id()])
        .env_remove("CARGO_TARGET_DIR");
    if opts.offline {
        c.arg("--offline");
    }
    if opts.locked {
        c.arg("--locked");
    }
    let out = c.output().context("build the copy")?;
    ensure!(
        out.status.success(),
        "the copy does not build:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let app = match board.product() {
        None => crate::board::MB3.app,
        Some(_) => "app-purifier",
    };
    Ok(copy
        .join("mcu/target")
        .join(board.program())
        .join(cargo::TARGET)
        .join("release")
        .join(app))
}

/// The names of a suite's scenarios.
fn tests_of(board: Board, elf: &Path, suite: &str) -> Result<Vec<String>> {
    let out = sim::command(board, elf, None, Some(suite))?
        .args(["--", "--list", "--format", "terse"])
        .output()?;
    ensure!(
        out.status.success(),
        "{suite} does not build:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?
        .lines()
        .filter_map(|l| l.strip_suffix(": test"))
        .map(str::to_owned)
        .collect())
}

/// Run these scenarios only. The others say nothing about the defect, and every one
/// runs on the packed file of its board anyway.
fn scenarios<'a>(
    board: Board,
    elf: &Path,
    suite: &str,
    names: impl Iterator<Item = &'a String>,
) -> Result<Output> {
    Ok(sim::command(board, elf, None, Some(suite))?
        .args(["--", "--exact"])
        .args(names)
        .output()?)
}

pub fn run(only: Option<&str>, shard: Option<&str>, opts: CargoOpts) -> Result<()> {
    let root = cargo::root()?;
    let repository = root.parent().context("repository")?;
    let dir = repository.join("sim/cortexsim/mutants");
    let all = load(&dir)?;
    let selected = select(&all, only, shard)?;
    // Not below `mcu`: Cargo would add its configuration to the copy's own.
    let tree = repository.join("sim/cortexsim/target/defects");
    copy(repository, &tree)?;
    // The scenarios that judge, each found to pass without a defect.
    let mut passed: Vec<(Board, &str, String)> = Vec::new();
    // Every one runs, so one wrong verdict does not hide the next.
    let mut wrong: Vec<&str> = Vec::new();
    for mutant in &selected {
        let suite = mutant.suite.as_str();
        if !passed
            .iter()
            .any(|(b, s, _)| (*b, *s) == (mutant.board, suite))
        {
            // All that the defects of this suite name, in one run.
            let wanted: Vec<&str> = selected
                .iter()
                .filter(|m| (m.board, m.suite.as_str()) == (mutant.board, suite))
                .flat_map(|m| m.fails.iter().map(|f| f.0.as_str()))
                .collect();
            let elf = build(&tree, mutant.board, opts)?;
            let tests = tests_of(mutant.board, &elf, suite)?;
            for name in wanted {
                let test = tests
                    .iter()
                    .find(|t| same(t, name))
                    .with_context(|| format!("{suite} has no scenario {name}"))?;
                passed.push((mutant.board, suite, test.clone()));
            }
            let judges = passed
                .iter()
                .filter(|p| (p.0, p.1) == (mutant.board, suite))
                .map(|p| &p.2);
            let out = scenarios(mutant.board, &elf, suite, judges)?;
            if !out.status.success() {
                print!("{}", String::from_utf8_lossy(&out.stdout));
                bail!("{suite} fails without a defect: it cannot judge one");
            }
        }
        let judges = passed.iter().filter(|(b, s, test)| {
            (*b, *s) == (mutant.board, suite) && mutant.fails.iter().any(|f| same(test, &f.0))
        });
        let file = dir.join(format!("{}.patch", mutant.name));
        patch(&tree, &file, false)?;
        let result = build(&tree, mutant.board, opts)
            .and_then(|elf| scenarios(mutant.board, &elf, suite, judges.map(|p| &p.2)));
        patch(&tree, &file, true)?;
        let out = result.with_context(|| mutant.name.clone())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let verdict = if out.status.success() {
            Err(anyhow::anyhow!("no scenario failed"))
        } else {
            verify(&text, &mutant.fails)
        };
        match verdict {
            Ok(()) => println!("{} noticed", mutant.name),
            Err(e) => {
                println!("{} NOT noticed: {e:#}\n{text}", mutant.name);
                println!("{}", String::from_utf8_lossy(&out.stderr));
                wrong.push(&mutant.name);
            }
        }
    }
    if !wrong.is_empty() {
        bail!("not noticed, or for another reason: {}", wrong.join(", "));
    }
    Ok(())
}

fn load(dir: &Path) -> Result<Vec<Mutant>> {
    let mut all = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "patch") {
            let name = path.file_stem().context("no name")?.to_string_lossy();
            all.push(parse(&name, &fs::read_to_string(&path)?)?);
        }
    }
    // The defects of one suite follow each other.
    all.sort_by(|a, b| (a.board.id(), &a.suite, &a.name).cmp(&(b.board.id(), &b.suite, &b.name)));
    Ok(all)
}

/// `S1 Door Open ... 50 ms` and `s1_door_open_..._50_ms` are the same scenario.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    plain(a) == plain(b)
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
            .find(|f| same(f, scenario))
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

    const OUTPUT: &str = "\nrunning 3 tests\ntest s1_door_open ... FAILED\ntest other ... ok\n\
        test s2_stall ... FAILED\n\nfailures:\n\n---- s1_door_open stdout ----\n\n\
        thread panicked:\nS1: clock still running\n\n---- s2_stall stdout ----\n\n\
        thread panicked:\nS2: stalled\n\n\nfailures:\n    s1_door_open\n    s2_stall\n";

    fn fails(scenario: &str, message: &str) -> [(String, String); 1] {
        [(scenario.to_owned(), message.to_owned())]
    }

    #[test]
    fn a_scenario_counts_only_with_its_own_message() {
        assert!(verify(OUTPUT, &fails("S1 Door Open", "S1: clock")).is_ok());
        assert!(verify(OUTPUT, &fails("S1 Door Open", "S2: stalled")).is_err());
        assert!(verify(OUTPUT, &fails("Other", "")).is_err());
        assert!(verify(OUTPUT, &fails("Missing", "")).is_err());
    }

    #[test]
    fn a_patch_names_its_board_suite_and_scenarios() {
        let m = parse(
            "x",
            "Why.\n\nBoard: vb4\nSuite: pro\nFails: A B: c: d\n--- a/f\nSuite: no\n",
        )
        .unwrap();
        assert_eq!((m.board, m.suite.as_str()), (Board::Vb4, "pro"));
        assert_eq!(m.fails, [("A B".to_owned(), "c: d".to_owned())]);
        assert!(parse("x", "Suite: pro\n--- a/f\n").is_err());
        assert!(parse("x", "Fails: A: b\n--- a/f\n").is_err());
    }

    #[test]
    fn the_parts_cover_every_patch_once() {
        let all = load(&cargo::root().unwrap().join("../sim/cortexsim/mutants")).unwrap();
        assert!(all.len() > 40);
        let names = |shard: &str| -> Vec<&str> {
            select(&all, None, Some(shard))
                .unwrap()
                .iter()
                .map(|m| m.name.as_str())
                .collect()
        };
        let parts: Vec<&str> = ["1/4", "2/4", "3/4", "4/4"]
            .into_iter()
            .flat_map(names)
            .collect();
        assert_eq!(
            parts,
            all.iter().map(|m| m.name.as_str()).collect::<Vec<_>>()
        );
        for bad in ["0/2", "3/2", "2", "a/2", "1/999"] {
            assert!(select(&all, None, Some(bad)).is_err());
        }
        assert!(select(&all, Some("missing"), None).is_err());
    }
}
