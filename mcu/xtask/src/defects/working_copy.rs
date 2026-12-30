//! The copy of the sources that takes the defects: it follows the tracked files, takes a patch
//! and gives it back, and is built with the ordinary command.
use crate::{
    board::Target,
    cargo::{self, CargoOpts},
    pack::DEFECT,
};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

pub fn patch(tree: &Path, patch: &Path, reverse: bool) -> Result<()> {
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
pub fn copy(repository: &Path, to: &Path, directories: &[&str]) -> Result<()> {
    let list = Command::new("git")
        .current_dir(repository)
        .args(["ls-files", "-z", "--"])
        .args(directories)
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
    for directory in directories {
        prune(&to.join(directory), &wanted)?;
    }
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

pub fn build(copy: &Path, board: Target, opts: CargoOpts) -> Result<PathBuf> {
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
        .join(cargo::target(board))
        .join("release")
        .join(crate::board::APP))
}
