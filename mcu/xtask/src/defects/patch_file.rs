//! The patches of sim/cortexsim/defects: what the header of each names, and which of them a
//! run takes.
use crate::board::Board;
use anyhow::{Context, Result, ensure};

use std::{fs, path::Path};

/// A patch and what its header says.
#[derive(Debug, PartialEq, Eq)]
pub struct Defect {
    pub name: String,
    pub board: Board,
    /// The test file of sim/cortexsim.
    pub suite: String,
    /// Scenario and the start of its failure message.
    pub fails: Vec<(String, String)>,
}

impl Defect {
    pub fn scenarios(&self) -> impl Iterator<Item = &str> {
        self.fails.iter().map(|f| f.0.as_str())
    }
}

fn parse(name: &str, patch: &str) -> Result<Vec<Defect>> {
    let mut boards = Vec::new();
    let mut suite = "";
    let mut fails = Vec::new();
    for line in patch.lines().take_while(|l| !l.starts_with("--- ")) {
        if let Some(ids) = line.strip_prefix("Board: ") {
            for id in ids.split_whitespace() {
                let board: Board = id
                    .parse()
                    .map_err(|e| anyhow::anyhow!("{name}: board {id}: {e}"))?;
                ensure!(!boards.contains(&board), "{name}: repeated board {id}");
                boards.push(board);
            }
        } else if let Some(value) = line.strip_prefix("Suite: ") {
            suite = value;
        } else if let Some(value) = line.strip_prefix("Fails: ") {
            fails.push(
                value.split_once(": ").with_context(|| {
                    format!("{name}: expected `scenario: message`, not {value}")
                })?,
            );
        }
    }
    ensure!(!boards.is_empty(), "{name} names no board");
    ensure!(!suite.is_empty(), "{name} names no suite");
    ensure!(!fails.is_empty(), "{name} names no scenario");
    // Match the simulator's module selection. Keep the shared judge and
    // any hardware-specific judges together on a single source patch.
    for (test, _) in &fails {
        ensure!(
            boards.iter().any(|b| crate::sim::is_for(*b, test)),
            "{name}: no board runs {test}"
        );
    }
    for board in &boards {
        ensure!(
            fails
                .iter()
                .any(|(test, _)| crate::sim::is_for(*board, test)),
            "{name}: no judge for {}",
            board.id()
        );
    }
    Ok(boards
        .into_iter()
        .map(|board| Defect {
            name: name.to_owned(),
            board,
            suite: suite.to_owned(),
            fails: fails
                .iter()
                .filter(|(test, _)| crate::sim::is_for(board, test))
                .map(|(test, message)| {
                    // Scenarios are grouped by hardware even for products sharing a board.
                    let module = board.hardware().reference().id();
                    (
                        test.replace("{board}", module),
                        message.replace("{board}", module),
                    )
                })
                .collect(),
        })
        .collect())
}

/// Those named, or one of several equal parts of all.
pub fn select<'a>(
    all: &'a [Defect],
    only: Option<&str>,
    shard: Option<&str>,
) -> Result<Vec<&'a Defect>> {
    if let Some(names) = only {
        let mut selected = Vec::new();
        for name in names.split(',') {
            let before = selected.len();
            selected.extend(all.iter().filter(|d| d.name == name));
            ensure!(selected.len() > before, "no patch for {name}");
        }
        return Ok(selected);
    }
    let Some(shard) = shard else {
        return Ok(all.iter().collect());
    };
    let (index, count) = shard
        .split_once('/')
        .context("expected a part such as 1/8")?;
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

pub fn load(dir: &Path) -> Result<Vec<Defect>> {
    let mut all = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "patch") {
            let name = path.file_stem().context("no name")?.to_string_lossy();
            all.extend(parse(&name, &fs::read_to_string(&path)?)?);
        }
    }
    // The defects of one suite follow each other.
    all.sort_by(|a, b| (a.board.id(), &a.suite, &a.name).cmp(&(b.board.id(), &b.suite, &b.name)));
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cargo;

    #[test]
    fn a_patch_names_its_board_suite_and_scenarios() {
        let d = parse(
            "x",
            "Why.\n\nBoard: vb4\nSuite: four_pro\nFails: vb4::a_b: c: d\n--- a/f\nSuite: no\n",
        )
        .unwrap();
        let d = &d[0];
        assert_eq!((d.board, d.suite.as_str()), (Board::Vb4, "four_pro"));
        assert_eq!(d.fails, [("vb4::a_b".to_owned(), "c: d".to_owned())]);
        assert!(parse("x", "Suite: four_pro\n--- a/f\n").is_err());
        assert!(parse("x", "Fails: a: b\n--- a/f\n").is_err());
    }

    #[test]
    fn a_shared_defect_runs_on_each_board_it_names() {
        let cases = parse(
            "x",
            "Board: mb5 vb4\nSuite: safety\nFails: {board}::check: missing",
        )
        .unwrap();
        let selected = select(&cases, Some("x"), None).unwrap();
        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].fails[0].0, "mb5::check");
        assert_eq!(selected[1].fails[0].0, "vb4::check");
    }

    #[test]
    fn board_specific_checks_supplement_the_shared_judge() {
        let header = "Board: mb3 mb5\nSuite: particles\nFails: mb3::only: speed";
        assert!(parse("x", header).is_err());
        let cases = parse("x", &format!("{header}\nFails: common: bad checksum")).unwrap();
        assert_eq!(cases[0].fails.len(), 2);
        assert_eq!(cases[1].fails, [("common".into(), "bad checksum".into())]);
        assert!(parse("x", &format!("{header}\nFails: vb4::other: speed")).is_err());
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
        let parts: Vec<&str> = ["1/8", "2/8", "3/8", "4/8", "5/8", "6/8", "7/8", "8/8"]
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
