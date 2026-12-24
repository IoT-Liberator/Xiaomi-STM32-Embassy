//! Workspace development commands.
mod board;
mod cargo;
mod faults;
mod mutants;
mod pack;
mod product;
mod sim;
mod size;
mod startup;

use anyhow::{Context, Result};
use board_3h::flash_map::{self, Region};
use clap::{Parser, Subcommand};
use std::{env, fs};

/// Build and inspect the MCU workspace.
#[derive(Parser)]
struct Args {
    /// Select a board. Only mb3 produces the 3H stock slot.
    #[arg(long, global = true, value_enum, default_value = "mb3")]
    board: board::Board,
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
    /// Copy a file for a release, if docs/UNITS.md says that it ran on a unit.
    Release {
        file: std::path::PathBuf,
        /// Directory for the copy.
        #[arg(long)]
        out: std::path::PathBuf,
    },
    /// Validate a file without installing it.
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
        /// A received copy, which must be the same as the packed file.
        #[arg(long)]
        transfer: Option<std::path::PathBuf>,
        /// Extra arguments passed to `cargo test` after `--`.
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Check that the scenarios reject every defect of sim/cortexsim/mutants.
    SimMutants {
        /// Run only these, comma-separated.
        #[arg(long)]
        only: Option<String>,
        /// Run one of several equal parts, e.g. 1/4 through 4/4.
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
    let board = args.board;
    match args.command {
        Task::CheckBoard => board.check(opts)?,
        Task::Build | Task::Size { .. } | Task::Faults => {
            let elfs = cargo::build(board, opts)?;
            match board.product() {
                Some(t) => product::run(t, &elfs[0], &args.command)?,
                None => slot(&elfs, &args.command)?,
            }
            for elf in elfs {
                println!("{}", elf.display());
            }
        }
        Task::Pack { out } => {
            pack::build(board, out, opts)?;
        }
        Task::Release { file, out } => pack::release(board, &file, &out)?,
        Task::Verify { image } => match board.product() {
            Some(t) => product::verify(t, &image)?,
            None => {
                let header = slot_image::verify(&fs::read(image)?, &flash_map::SLOT_LAYOUT)?;
                println!("mb3 length={} CRC={:#010x}", header.len, header.crc);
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
                    "--exclude",
                    board::MB3.app,
                    "--exclude",
                    board::MB3.boot,
                    "--exclude",
                    board::MB3.board,
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
                opts,
            )?;
            for board in board::Board::ALL {
                board.lint(opts)?;
            }
        }
        Task::Test => {
            cargo::run(
                &[
                    "test",
                    "-p",
                    "app-purifier",
                    "-p",
                    "product-inputs",
                    "-p",
                    "purifier-ports",
                    "-p",
                    "eeprom-3h",
                    "-p",
                    "drv-pms",
                    "-p",
                    "drv-sht3x",
                    "-p",
                    "purifier-sensors",
                    "-p",
                    "drv-sht4x",
                    "-p",
                    "drv-sensirion",
                    "-p",
                    "drv-clrc663",
                    "-p",
                    "drv-ee24",
                    "-p",
                    "drv-ssd1327",
                    "-p",
                    "drv-ssd1320",
                    "-p",
                    "display-core",
                    "-p",
                    "ui-3h",
                    "-p",
                    "purifier-ui",
                    "-p",
                    "panel-service",
                    "-p",
                    "pairing-qr",
                    "-p",
                    "miio-device",
                    "-p",
                    "purifier-core",
                    "-p",
                    "purifier-profiles",
                    "-p",
                    "link-service",
                    "-p",
                    "purifier-runtime",
                    "-p",
                    "slot-image",
                    "-p",
                    "xtask",
                    "-p",
                    board::MB3.board,
                ],
                opts,
            )?;
        }
        Task::Sim { transfer, args } => sim::run(board, transfer.as_deref(), &args, opts)?,
        Task::SimMutants { only, shard } => mutants::run(only.as_deref(), shard.as_deref(), opts)?,
    }
    Ok(())
}

/// Size and fault handlers of the 3H images.
fn slot(elfs: &[std::path::PathBuf], command: &Task) -> Result<()> {
    let [app, boot] = elfs else {
        anyhow::bail!("expected the application and the boot stage");
    };
    let read = |path: &std::path::PathBuf| {
        fs::read(path).with_context(|| format!("read {}", path.display()))
    };
    match command {
        Task::Size { budget_kib } => {
            let region = Region {
                start: flash_map::APP_BASE,
                len: flash_map::PRIMARY_SLOT.end() - flash_map::APP_BASE,
            };
            let budget = u64::from(budget_kib.unwrap_or(flash_map::APP_SIZE_BUDGET / 1024)) * 1024;
            for (path, limit) in [(app, Some(budget)), (boot, None)] {
                let report = size::check(size::flash_usage(&read(path)?)?, limit, &region)?;
                println!("section                  address      bytes");
                for section in report.sections {
                    println!(
                        "{:<24} {:#010x} {:>8}",
                        section.name, section.address, section.size
                    );
                }
                println!("{:<24}          {:>8}", "total", report.total);
            }
        }
        Task::Faults => {
            let bytes = read(app)?;
            faults::check(&bytes)?;
            startup::check(&bytes)?;
        }
        _ => {}
    }
    Ok(())
}
