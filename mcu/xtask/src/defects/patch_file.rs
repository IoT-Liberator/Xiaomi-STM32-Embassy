//! The patches of sim/cortexsim/defects: what the header of each names, and which of them a
//! run takes.
use crate::board::Board;
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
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
pub fn select<'a>(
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

pub fn load(dir: &Path) -> Result<Vec<Defect>> {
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
