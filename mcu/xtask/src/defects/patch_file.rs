//! The patches of sim/cortexsim/defects: what the header of each names, and which of them a
//! run takes.
use crate::board::Target;
use anyhow::{Context, Result, ensure};

use std::{fs, path::Path};

/// A patch and what its header says.
#[derive(Debug, PartialEq, Eq)]
pub struct Defect {
    pub name: String,
    pub board: Target,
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

// A single source change can have different observers on the two runtimes.
// Each Board block names one suite and the failures expected for its targets.
fn parse(name: &str, patch: &str) -> Result<Vec<Defect>> {
    let mut cases = Vec::new();
    let mut start = 0;
    for line in patch.lines().take_while(|l| !l.starts_with("--- ")) {
        if let Some(ids) = line.strip_prefix("Board: ") {
            start = cases.len();
            for id in ids.split_whitespace() {
                let board: Target = id
                    .parse()
                    .map_err(|e| anyhow::anyhow!("{name}: board {id}: {e}"))?;
                ensure!(
                    !cases.iter().any(|d: &Defect| d.board == board),
                    "{name}: repeated board {id}"
                );
                cases.push(Defect {
                    name: name.to_owned(),
                    board,
                    suite: String::new(),
                    fails: vec![],
                });
            }
            ensure!(cases.len() > start, "{name} names no board");
        } else if let Some(suite) = line.strip_prefix("Suite: ") {
            for case in &mut cases[start..] {
                case.suite = suite.to_owned();
            }
        } else if let Some(value) = line.strip_prefix("Fails: ") {
            let (test, message) = value
                .split_once(": ")
                .with_context(|| format!("{name}: expected scenario: message"))?;
            ensure!(
                !message.trim().is_empty(),
                "{name}: missing failure description for {test}"
            );
            let mut used = false;
            for case in &mut cases[start..] {
                let module = match case.board {
                    Target::Buffered(model) if crate::sim::is_for(model, test) => {
                        model.hardware().reference().id()
                    }
                    Target::Polled(_)
                        if test
                            .split("::")
                            .any(|part| part == "{board}" || part == case.board.id()) =>
                    {
                        case.board.id()
                    }
                    _ => continue,
                };
                case.fails.push((
                    test.replace("{board}", module),
                    message.replace("{board}", module),
                ));
                used = true;
            }
            ensure!(used, "{name}: no board runs {test}");
        }
    }
    ensure!(!cases.is_empty(), "{name} names no board");
    for case in &cases {
        ensure!(!case.suite.is_empty(), "{name} names no suite");
        ensure!(
            !case.fails.is_empty(),
            "{name}: no judge for {}",
            case.board.id()
        );
    }
    Ok(cases)
}

/// Those named, or one of several equal parts of all.
pub fn select<'a>(
    all: &'a [Defect],
    only: Option<&str>,
    shard: Option<&str>,
) -> Result<Vec<&'a Defect>> {
    if let Some(names) = only {
        // Preserve the loader's grouping by profile and suite.
        let names: Vec<_> = names.split(',').collect();
        for name in &names {
            ensure!(all.iter().any(|d| d.name == *name), "no patch for {name}");
        }
        return Ok(all
            .iter()
            .filter(|d| names.contains(&d.name.as_str()))
            .collect());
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
    for folder in [dir.to_owned(), dir.join("segmented")] {
        for entry in fs::read_dir(&folder).with_context(|| format!("read {}", folder.display()))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "patch") {
                let relative = path.strip_prefix(dir)?.with_extension("");
                let name = relative.to_string_lossy().replace('\\', "/");
                all.extend(parse(&name, &fs::read_to_string(&path)?)?);
            }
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
            "Why.\n\nBoard: vb4\nSuite: transfer_boot\nFails: vb4::a_b: c: d\n--- a/f\nSuite: no\n",
        )
        .unwrap();
        let d = &d[0];
        assert_eq!(
            (d.board, d.suite.as_str()),
            ("vb4".parse::<Target>().unwrap(), "transfer_boot")
        );
        assert_eq!(d.fails, [("vb4::a_b".to_owned(), "c: d".to_owned())]);
        assert!(parse("x", "Suite: transfer_boot\n--- a/f\n").is_err());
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
    fn one_patch_can_have_separate_judges_for_different_panel_interfaces() {
        let header = "Board: mb3 mb5\nSuite: particles\nFails: common: bad checksum\nBoard: mb4 rmb1\nSuite: segmented\nFails: particles::{board}: bad sample";
        let cases = parse("x", header).unwrap();
        assert_eq!(cases.len(), 4);
        assert_eq!(cases[0].fails, [("common".into(), "bad checksum".into())]);
        assert_eq!(cases[2].suite, "segmented");
        assert_eq!(
            cases[2].fails,
            [("particles::mb4".into(), "bad sample".into())]
        );
        assert!(parse("x", &format!("{header}\nBoard: mb3")).is_err());
    }

    #[test]
    fn the_parts_cover_every_patch_once() {
        let all = load(&cargo::root().unwrap().join("../sim/cortexsim/defects")).unwrap();
        for bad in ["0/2", "3/2", "2", "a/2", "1/999"] {
            assert!(select(&all, None, Some(bad)).is_err());
        }
        assert!(select(&all, Some("missing"), None).is_err());
        let (oled, segments): (Vec<_>, Vec<_>) = all
            .into_iter()
            .partition(|case| matches!(case.board, Target::Buffered(_)));
        for (family, parts) in [(oled, 8), (segments, 4)] {
            let mut selected = Vec::new();
            for part in 1..=parts {
                let shard = format!("{part}/{parts}");
                selected.extend(select(&family, None, Some(&shard)).unwrap());
            }
            assert!(selected.into_iter().eq(&family));
        }
    }
}
