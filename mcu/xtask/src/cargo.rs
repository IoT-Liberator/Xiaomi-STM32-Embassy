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

/// Run cargo and require it to fail with `expect` in its error output.
pub fn must_fail(args: &[&str], expect: &str, opts: CargoOpts) -> Result<()> {
    let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| env!("CARGO").into()));
    cmd.current_dir(root()?);
    if opts.offline {
        cmd.arg("--offline");
    }
    if opts.locked {
        cmd.arg("--locked");
    }
    let out = cmd.args(args).output().context("run cargo")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.success() {
        bail!("cargo {} succeeded but must fail", args.join(" "));
    }
    if !stderr.contains(expect) {
        bail!(
            "cargo {} failed without \"{expect}\":\n{stderr}",
            args.join(" ")
        );
    }
    Ok(())
}

pub fn build(
    fw: crate::board::Firmware,
    release: bool,
    sim: bool,
    opts: CargoOpts,
) -> Result<(PathBuf, Option<PathBuf>)> {
    let mut app = vec!["build", "-p", fw.app, "--target", TARGET];
    if release {
        app.push("--release");
    }
    if sim {
        app.extend([
            "--no-default-features",
            "--features",
            "sim",
            "--target-dir",
            "target/sim",
        ]);
    }
    run(&app, opts)?;
    if !sim {
        let mut boot = vec!["build", "-p", fw.boot, "--target", TARGET];
        if release {
            boot.push("--release");
        }
        run(&boot, opts)?;
    }
    let dir = root()?
        .join(if sim { "target/sim" } else { "target" })
        .join(TARGET)
        .join(if release { "release" } else { "debug" });
    Ok((
        dir.join(fw.app),
        if sim { None } else { Some(dir.join(fw.boot)) },
    ))
}
