use anyhow::{Context, Result, bail};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

pub const TARGET: &str = "thumbv7em-none-eabihf";

#[derive(Clone, Copy)]
pub struct CargoOpts {
    pub offline: bool,
    pub locked: bool,
}

pub fn root() -> Result<PathBuf> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .context("workspace root")?
        .to_path_buf())
}

/// The first eight digits of the commit, for `91:5`. Empty with uncommitted
/// changes or without Git: such an image is not named after a commit.
fn commit() -> &'static str {
    static COMMIT: OnceLock<String> = OnceLock::new();
    COMMIT.get_or_init(|| {
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(root().ok()?)
                .output()
                .ok()?;
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        };
        match git(&["status", "--porcelain", "--untracked-files=no"]) {
            Some(changes) if changes.is_empty() => git(&["rev-parse", "HEAD"])
                .and_then(|id| id.get(..8).map(str::to_owned))
                .unwrap_or_default(),
            _ => String::new(),
        }
    })
}

pub fn run(args: &[&str], opts: CargoOpts) -> Result<()> {
    let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| env!("CARGO").into()));
    cmd.current_dir(root()?).env("FIRMWARE_BUILD", commit());
    if opts.offline {
        cmd.arg("--offline");
    }
    if opts.locked && args.first() != Some(&"fmt") {
        cmd.arg("--locked");
    }
    let status = cmd.args(args).status().context("run cargo")?;
    if !status.success() {
        bail!("cargo command failed: {status}");
    }
    Ok(())
}

/// Build the firmware of a board: always the release image, there is no other.
/// Returns the ELF.
pub fn build(board: crate::board::Board, opts: CargoOpts) -> Result<PathBuf> {
    let dir = format!("target/{}", board.program());
    let package = match board.product() {
        None => crate::board::MB3.app,
        Some(_) => "app-purifier",
    };
    let mut args = vec![
        "build",
        "--release",
        "-p",
        package,
        "--target",
        TARGET,
        "--target-dir",
        &dir,
    ];
    if board.product().is_some() {
        args.extend(["--no-default-features", "--features", board.program()]);
    }
    if board.program() == "f412" {
        // Three boards in one: only the smaller code leaves some room.
        args.extend(["--config", "profile.release.opt-level=\"z\""]);
    }
    run(&args, opts)?;
    Ok(root()?
        .join(&dir)
        .join(TARGET)
        .join("release")
        .join(package))
}
