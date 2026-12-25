//! Deliberate defects the scenarios must notice. Each is a patch in
//! sim/cortexsim/defects. It goes into a copy of the sources, the copy is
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
struct Defect {
    name: String,
    board: Board,
    /// The test file of sim/cortexsim.
    suite: String,
    /// Scenario and the start of its failure message.
    fails: Vec<(String, String)>,
}

impl Defect {
    fn scenarios(&self) -> impl Iterator<Item = &str> {
        self.fails.iter().map(|f| f.0.as_str())
    }
}

fn parse(name: &str, patch: &str) -> Result<Defect> {
    let mut defect = Defect {
        name: name.to_owned(),
        board: Board::Mb3,
        suite: String::new(),
        fails: Vec::new(),
    };
    for line in patch.lines().take_while(|l| !l.starts_with("--- ")) {
        if let Some(board) = line.strip_prefix("Board: ") {
            defect.board = Board::from_str(board, false)
                .map_err(|e| anyhow::anyhow!("{name}: board {board}: {e}"))?;
        } else if let Some(suite) = line.strip_prefix("Suite: ") {
            suite.clone_into(&mut defect.suite);
        } else if let Some(fails) = line.strip_prefix("Fails: ") {
            let (scenario, message) = fails
                .split_once(": ")
                .with_context(|| format!("{name}: expected `scenario: message`, not {fails}"))?;
            defect.fails.push((scenario.to_owned(), message.to_owned()));
        }
    }
    ensure!(!defect.suite.is_empty(), "{name} names no suite");
    ensure!(!defect.fails.is_empty(), "{name} names no scenario");
    Ok(defect)
}

/// Those named, or one of several equal parts of all.
fn select<'a>(
    all: &'a [Defect],
    only: Option<&str>,
    shard: Option<&str>,
) -> Result<Vec<&'a Defect>> {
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
    Ok(copy
        .join("mcu/target")
        .join(board.id())
        .join(cargo::TARGET)
        .join("release")
        .join(board.app()))
}

pub fn run(only: Option<&str>, shard: Option<&str>, opts: CargoOpts) -> Result<()> {
    let root = cargo::root()?;
    let repository = root.parent().context("repository")?;
    let dir = repository.join("sim/cortexsim/defects");
    let all = load(&dir)?;
    let selected = select(&all, only, shard)?;
    // Not below `mcu`: Cargo would add its configuration to the copy's own.
    let tree = repository.join("sim/cortexsim/target/defects");
    copy(repository, &tree)?;
    // Suites whose judging scenarios were found to pass without a defect.
    let mut passed: Vec<(Board, &str)> = Vec::new();
    // Every one runs, so one wrong verdict does not hide the next.
    let mut wrong: Vec<&str> = Vec::new();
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
            let known = sim::scenarios(defect.board, &elf, &[suite])?;
            for name in &judges {
                ensure!(
                    known.iter().any(|k| k == name),
                    "{suite} has no scenario {name} for {}",
                    defect.board.id()
                );
            }
            let out = judge(defect.board, &elf, suite, judges)?;
            if !out.status.success() {
                print!("{}", String::from_utf8_lossy(&out.stdout));
                bail!("{suite} fails without a defect: it cannot judge one");
            }
            passed.push((defect.board, suite));
        }
        let file = dir.join(format!("{}.patch", defect.name));
        patch(&tree, &file, false)?;
        let result = build(&tree, defect.board, opts)
            .and_then(|elf| judge(defect.board, &elf, suite, defect.scenarios()));
        patch(&tree, &file, true)?;
        let out = result.with_context(|| defect.name.clone())?;
        let text = String::from_utf8_lossy(&out.stdout);
        let verdict = if out.status.success() {
            Err(anyhow::anyhow!("no scenario failed"))
        } else {
            verify(&text, &defect.fails)
        };
        match verdict {
            Ok(()) => println!("{} noticed", defect.name),
            Err(e) => {
                println!("{} NOT noticed: {e:#}\n{text}", defect.name);
                println!("{}", String::from_utf8_lossy(&out.stderr));
                wrong.push(&defect.name);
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
) -> Result<Output> {
    Ok(sim::command(board, elf, None, &[suite])?
        .args(["--", "--exact"])
        .args(names)
        .output()?)
}

fn load(dir: &Path) -> Result<Vec<Defect>> {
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

    #[test]
    fn a_patch_names_its_board_suite_and_scenarios() {
        let d = parse(
            "x",
            "Why.\n\nBoard: vb4\nSuite: four_pro\nFails: vb4::a_b: c: d\n--- a/f\nSuite: no\n",
        )
        .unwrap();
        assert_eq!((d.board, d.suite.as_str()), (Board::Vb4, "four_pro"));
        assert_eq!(d.fails, [("vb4::a_b".to_owned(), "c: d".to_owned())]);
        assert!(parse("x", "Suite: four_pro\n--- a/f\n").is_err());
        assert!(parse("x", "Fails: a: b\n--- a/f\n").is_err());
    }

    #[test]
    fn the_parts_cover_every_patch_once() {
        let all = load(&cargo::root().unwrap().join("../sim/cortexsim/defects")).unwrap();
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
