//! Workspace development commands. From mcu/, .cargo/config.toml expands
//! `cargo xtask` to this binary. Task::Build resolves a recipe in board.rs before calling Cargo.
//! Every purifier selector builds apps/purifier/src/main.rs. On 3H the loader
//! first enters apps/purifier/src/boot/slot_entry.rs, then the common startup.
mod artifacts;
mod board;
mod cargo;
mod catalogue;
mod defects;
mod elf;
mod entry_code;
mod inspect;
mod pack;
mod package;
mod purifier;
mod recipe;
mod release;
mod selection;
mod signature;
mod sim;
mod size;
mod startup;
mod thumb;
mod vectors;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use std::env;

/// Family selectors managed by xtask. Host commands clear the whole list.
const PRODUCT_SELECTORS: &[&str] = &[board::PRODUCT_SELECTOR];

/// Build and inspect the MCU workspace.
#[derive(Parser)]
struct Args {
    /// Required for commands operating on a single firmware image.
    #[arg(long, visible_alias = "product", global = true)]
    board: Option<String>,
    /// Disable network access for cargo.
    #[arg(long, global = true)]
    offline: bool,
    /// Require the existing lockfile for cargo dependency resolution.
    #[arg(long, global = true)]
    locked: bool,
    #[command(subcommand)]
    command: Task,
}

#[derive(Subcommand)]
enum Task {
    /// List native purifier builds in registry order, including development images.
    Catalogue(catalogue::Options),
    /// Describe a product. Supply the firmware ELF to measure linked resources.
    Inspect {
        /// Explain peripheral divisors, resource assignments and their constraints.
        #[arg(long)]
        explain: bool,
        #[arg(long)]
        elf: Option<std::path::PathBuf>,
        /// Supplied by a matching simulator stack probe. Never a worst-case bound.
        #[arg(long, requires = "elf")]
        observed_stack_bytes: Option<u32>,
    },
    /// Check HAL peripheral and timer types without linking or running firmware.
    CheckBoard,
    /// Build the firmware of the board. There is one build: the release image.
    Build,
    /// Check flash usage.
    Size {
        /// Override the application budget in KiB.
        #[arg(long)]
        budget_kib: Option<u32>,
    },
    /// Build the board's file: the one that is simulated and, for a board that
    /// was tried on a unit, released.
    Pack {
        /// Output path.
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
    /// Build unsigned development applications for every purifier selector.
    Artifacts {
        /// Empty output directory.
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Collect a release: signed copies of files that ran on a unit (docs/validation/units.md),
    /// the public key and the checksums. The files say for which board they are.
    Release {
        #[arg(required = true)]
        files: Vec<std::path::PathBuf>,
        /// Public key of the releases, PEM.
        #[arg(long)]
        public_key: std::path::PathBuf,
        /// Empty directory for the result.
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Check file format without installing. The 4 and 4 Pro share a format.
    Verify { image: std::path::PathBuf },
    /// Authenticate a distribution package and extract its complete native file before transport framing.
    Extract {
        image: std::path::PathBuf,
        /// Trusted public key in PEM format for this verification.
        #[arg(long)]
        public_key: std::path::PathBuf,
        /// New file to receive the native image.
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Check release fault handlers.
    Faults,
    /// Format the workspace.
    Fmt {
        /// Check formatting without writing files.
        #[arg(long)]
        check: bool,
    },
    /// Run host and firmware clippy checks.
    Lint,
    /// Run host tests.
    Test,
    /// Run the scenarios of the board on CortexSim, on the packed file.
    Sim {
        /// Only the scenarios whose names contain one of these words.
        names: Vec<String>,
        /// Only one test file of sim/cortexsim/tests, e.g. restart.
        #[arg(long)]
        suite: Option<String>,
        /// Options of the test program after `--`, e.g. --nocapture.
        #[arg(last = true)]
        options: Vec<String>,
    },
    /// Check that the scenarios reject every defect of sim/cortexsim/defects.
    SimDefects {
        /// Check the segment panels instead of the OLED images.
        #[arg(long)]
        segmented: bool,
        /// Run only these, comma-separated.
        #[arg(long)]
        only: Option<String>,
        /// Run one of several equal parts, e.g. 1/8 through 8/8.
        #[arg(long, conflicts_with = "only")]
        shard: Option<String>,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let opts = cargo::CargoOpts {
        offline: args.offline || env::var("XTASK_OFFLINE").is_ok_and(|v| v == "1"),
        locked: args.locked || env::var("XTASK_LOCKED").is_ok_and(|v| v == "1"),
    };
    let product = || {
        let id = args.board.as_deref().context(
            "select the firmware with --board <selector> (see docs/development/build-targets.md)",
        )?;
        selection::Product::select(id)
    };
    let board = || product()?.native();
    match args.command {
        Task::Catalogue(options) => catalogue::run(options)?,
        Task::Inspect {
            explain,
            elf,
            observed_stack_bytes,
        } => inspect::run(
            args.board
                .as_deref()
                .context("choose --product <selector>")?,
            elf.as_deref(),
            observed_stack_bytes,
            explain,
        )?,
        Task::CheckBoard => board::check(board()?, opts)?,
        Task::Build | Task::Size { .. } | Task::Faults => product()?.build(&args.command, opts)?,
        Task::Pack { out } => product()?.pack(out, opts)?,
        Task::Artifacts { out } => artifacts::collect(&out, opts)?,
        Task::Release {
            files,
            public_key,
            out,
        } => release::release(&files, &public_key, &out)?,
        Task::Verify { image } => product()?.verify(&image)?,
        Task::Extract {
            image,
            public_key,
            out,
        } => package::extract(board()?, &image, &public_key, &out)?,
        Task::Fmt { check } => {
            let mut a = vec!["fmt", "--all"];
            if check {
                a.extend(["--", "--check"]);
            }
            cargo::run(&a, opts)?;
        }
        Task::Lint => {
            // Host code once, then what runs on the controllers.
            cargo::run(
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
                opts,
            )?;
            for board in board::Target::all() {
                board::lint(board, opts)?;
            }
        }
        // The firmware itself does not build for the host.
        Task::Test => cargo::run(&["test", "--workspace"], opts)?,
        Task::Sim {
            names,
            suite,
            options,
        } => sim::run(board()?, suite.as_deref(), &names, &options, opts)?,
        Task::SimDefects {
            segmented,
            only,
            shard,
        } => defects::run(segmented, only.as_deref(), shard.as_deref(), opts)?,
    }
    Ok(())
}
