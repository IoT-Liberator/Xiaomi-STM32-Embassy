//! Cargo execution for host commands and firmware recipes. Export a
//! reproducible build identifier only for clean tracked source trees.
use anyhow::{Context, Result, bail};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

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

#[derive(Clone, Copy)]
pub struct Selection<'a> {
    pub variable: &'static str,
    pub value: &'a str,
}

pub fn run(args: &[&str], opts: CargoOpts) -> Result<()> {
    invoke(args, opts, None)
}

/// Clear inherited firmware selectors before applying this build's selection.
pub fn invoke(args: &[&str], opts: CargoOpts, selection: Option<Selection<'_>>) -> Result<()> {
    let mut cmd = Command::new(env::var_os("CARGO").unwrap_or_else(|| env!("CARGO").into()));
    cmd.current_dir(root()?).env("FIRMWARE_BUILD", commit());
    for name in crate::PRODUCT_SELECTORS {
        cmd.env_remove(name);
    }
    if let Some(selected) = selection {
        cmd.env(selected.variable, selected.value);
    }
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

/// The first eight digits of the commit. Empty with uncommitted
/// changes or without Git: such an image is not named after a commit.
pub(super) fn commit() -> &'static str {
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

/// Inputs resolved by the application adapter before Cargo runs.
pub struct Firmware<'a> {
    pub package: &'a str,
    pub selector: Selection<'a>,
    pub target: &'a str,
    pub features: &'a str,
}

impl Firmware<'_> {
    fn build_dir(selector: &str) -> String {
        format!("target/{selector}")
    }

    /// Workspace-relative path shared with the development artifact collector.
    pub fn elf_path(selector: &str, target: &str, package: &str) -> String {
        format!("{}/{target}/release/{package}", Self::build_dir(selector))
    }

    /// Build the same optimized image for simulation and installation.
    pub fn build(&self, opts: CargoOpts) -> Result<PathBuf> {
        invoke(
            &[
                "build",
                "--release",
                "-p",
                self.package,
                "--target",
                self.target,
                "--target-dir",
                &Self::build_dir(self.selector.value),
                "--no-default-features",
                "--features",
                self.features,
            ],
            opts,
            Some(self.selector),
        )?;
        Ok(root()?.join(Self::elf_path(
            self.selector.value,
            self.target,
            self.package,
        )))
    }
}
