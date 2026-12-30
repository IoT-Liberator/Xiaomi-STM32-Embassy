//! Workspace development commands. From mcu/, .cargo/config.toml expands
//! `cargo xtask` to this binary. Task::Build calls `cargo::build` in cargo.rs.
//! Every purifier selector builds apps/purifier/src/main.rs. On 3H the loader
//! first enters apps/purifier/src/boot/slot_entry.rs, then the common startup.
mod artifacts;
mod board;
mod cargo;
mod defects;
mod entry_code;
mod pack;
mod product;
mod release;
mod signature;
mod sim;
mod size;
mod startup;
mod thumb;
mod vectors;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use purifier_boards::flash_map::{self, Region};
use std::{env, fs};

/// Build and inspect the MCU workspace.
#[derive(Parser)]
struct Args {
    /// Required for commands operating on a single firmware image.
    #[arg(long, global = true)]
    board: Option<board::Target>,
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
    /// Collect a release: signed copies of files that ran on a unit (docs/UNITS.md),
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
    let board = || {
        args.board
            .context("select the firmware with --board <selector> (see docs/BUILD_TARGETS.md)")
    };
    match args.command {
        Task::CheckBoard => board::check(board()?, opts)?,
        Task::Build | Task::Size { .. } | Task::Faults => {
            let board = board()?;
            let elf = cargo::build(board, opts)?;
            match board {
                t if t.oled_hardware() != Some(purifier_models::Hardware::Mb3) => {
                    product::run(t, &elf, &args.command)?
                }
                _ => check_slot_elf(&elf, &args.command)?,
            }
            println!("{}", elf.display());
        }
        Task::Pack { out } => {
            pack::pack(board()?, out, opts)?;
        }
        Task::Artifacts { out } => artifacts::collect(&out, opts)?,
        Task::Release {
            files,
            public_key,
            out,
        } => release::release(&files, &public_key, &out)?,
        Task::Verify { image } => match board()? {
            t if t.oled_hardware() != Some(purifier_models::Hardware::Mb3) => {
                product::verify(t, &image)?
            }
            slot => {
                let header = slot_image::verify(&fs::read(image)?, &flash_map::SLOT_LAYOUT)?;
                println!(
                    "{} length={} CRC={:#010x}",
                    slot.id(),
                    header.len,
                    header.crc
                );
            }
        },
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

/// Size and fault handlers of the 3H image.
fn check_slot_elf(elf: &std::path::Path, command: &Task) -> Result<()> {
    let bytes = fs::read(elf).with_context(|| format!("read {}", elf.display()))?;
    match command {
        Task::Size { budget_kib } => {
            let region = Region {
                start: flash_map::APP_BASE,
                len: flash_map::PRIMARY_SLOT.end() - flash_map::APP_BASE,
            };
            let budget = u64::from(budget_kib.unwrap_or(flash_map::APP_SIZE_BUDGET / 1024)) * 1024;
            let report = size::check(size::flash_usage(&bytes)?, Some(budget), &region)?;
            println!("section                  address      bytes");
            for section in report.sections {
                println!(
                    "{:<24} {:#010x} {:>8}",
                    section.name, section.address, section.size
                );
            }
            println!("{:<24}          {:>8}", "total", report.total);
        }
        Task::Faults => {
            vectors::check(&bytes)?;
            startup::check(&bytes)?;
        }
        _ => {}
    }
    Ok(())
}
