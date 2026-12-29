//! Cortex-M0 fault injections. Only the isolated build is patched.
//! Mutated files never enter the pack or release path.
use super::{copy, patch, verify};
use anyhow::{Context, Result, ensure};
use std::process::Command;

pub fn run() -> Result<()> {
    let root = crate::cargo::root()?;
    let repo = root.parent().context("repository")?;
    let tree = repo.join("sim/cortexsim/target/defects/segmented");
    copy(repo, &tree, &["mcu"])?;
    let test = |prefix: &str| {
        Command::new(repo.join("sim/cortexsim/firmware/segmented/test.sh"))
            .arg(&tree)
            .arg(prefix)
            .output()
    };
    let baseline = test("baseline")?;
    let results = String::from_utf8_lossy(&baseline.stdout);
    print!("{results}");
    ensure!(
        baseline.status.success(),
        "segment panel baseline failed: {}",
        String::from_utf8_lossy(&baseline.stderr)
    );
    let boards = ["mb4", "mb4a", "rmb1"];
    for board in boards {
        ensure!(
            results
                .lines()
                .any(|line| line == format!("test {board} ... ok")),
            "missing baseline for {board}"
        );
    }
    for (name, reason) in [
        (
            "cortexsim/defects/segmented/missing-deadline",
            "deadline did not stop drive",
        ),
        (
            "cortexsim/defects/segmented/contact-ignored",
            "contact did not stop drive",
        ),
        (
            "cortexsim/defects/segmented/stall-ignored",
            "lost feedback did not stop drive",
        ),
        (
            "cortexsim/defects/pm-checksum-ignored",
            "accepted a bad checksum",
        ),
    ] {
        let file = repo.join(format!("sim/{name}.patch"));
        patch(&tree, &file, false)?;
        let deadline = name.ends_with("missing-deadline");
        let result = test(if deadline { "protection::" } else { "" });
        patch(&tree, &file, true)?;
        let out = result?;
        let text = String::from_utf8_lossy(&out.stdout);
        ensure!(!out.status.success(), "{name} went unnoticed");
        let expected = boards.map(|id| {
            let test = if deadline {
                format!("protection::{id}")
            } else {
                id.to_owned()
            };
            (test, reason.to_owned())
        });
        verify(&text, &expected)
            .with_context(|| format!("{name}: {text}\n{}", String::from_utf8_lossy(&out.stderr)))?;
        for board in boards {
            println!("{board} {name} noticed");
        }
    }
    Ok(())
}
