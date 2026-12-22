//! Workspace development commands.
mod board;
mod cargo;
mod cortexsim;
mod faults;
mod pack;
mod product;
mod sim;
mod size;
mod startup;
mod variants;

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
    /// Build firmware ELFs.
    Build {
        /// Build optimized firmware.
        #[arg(long)]
        release: bool,
        /// Build only the simulation app in a separate target directory.
        #[arg(long)]
        sim: bool,
    },
    /// Check release ELF flash usage.
    Size {
        /// Override the application budget in KiB.
        #[arg(long)]
        budget_kib: Option<u32>,
    },
    /// Pack the 3H slot or a model-specific emulator transfer.
    Pack {
        /// Use an existing ELF instead of building.
        #[arg(long)]
        elf: Option<std::path::PathBuf>,
        /// Output slot or simulated transfer path.
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
    /// Validate a local transfer or 3H slot image without installing it.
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
    /// Run the Renode simulation suites.
    Sim {
        /// Boot a received family transfer that matches the selected application.
        #[arg(long)]
        transfer: Option<std::path::PathBuf>,
        /// Run the scenarios on CortexSim instead of Renode.
        #[arg(long)]
        cortexsim: bool,
        /// Extra arguments passed to renode-test (or the CortexSim tests) after `--`.
        #[arg(last = true)]
        args: Vec<String>,
    },
    /// Check that simulation tests reject the registered mutants.
    SimMutants {
        /// Run only the comma-separated mutant names.
        #[arg(long)]
        only: Option<String>,
        /// Run a contiguous group of registered mutants, e.g. 1/4 through 4/4.
        #[arg(long, conflicts_with = "only")]
        shard: Option<String>,
        /// Run the scenarios on CortexSim instead of Renode.
        #[arg(long)]
        cortexsim: bool,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let opts = cargo::CargoOpts {
        offline: args.offline || env::var("XTASK_OFFLINE").is_ok_and(|v| v == "1"),
        locked: args.locked || env::var("XTASK_LOCKED").is_ok_and(|v| v == "1"),
    };
    if matches!(args.command, Task::CheckBoard) {
        return args.board.check(opts);
    }
    if let Some(t) = args.board.product() {
        return product::run(t, args.command, opts);
    }
    let fw = args.board.firmware()?;
    match args.command {
        Task::CheckBoard => unreachable!(),
        Task::Build { release, sim } => {
            let (app, boot) = cargo::build(fw, release, sim, opts)?;
            println!("{}", app.display());
            if let Some(boot) = boot {
                println!("{}", boot.display());
            }
        }
        Task::Size { budget_kib } => {
            let (app, boot) = cargo::build(fw, true, false, opts)?;
            let region = Region {
                start: flash_map::APP_BASE,
                len: flash_map::PRIMARY_SLOT.end() - flash_map::APP_BASE,
            };
            let budget = u64::from(budget_kib.unwrap_or(flash_map::APP_SIZE_BUDGET / 1024)) * 1024;
            for (path, limit) in [
                (app, Some(budget)),
                (boot.context("missing boot ELF")?, None),
            ] {
                let usage = size::flash_usage(
                    &fs::read(&path).with_context(|| format!("read {}", path.display()))?,
                )?;
                let report = size::check(usage, limit, &region)?;
                println!(
                    "{}\nsection                  address      bytes",
                    path.display()
                );
                for section in report.sections {
                    println!(
                        "{:<24} {:#010x} {:>8}",
                        section.name, section.address, section.size
                    );
                }
                println!("{:<24}          {:>8}", "total", report.total);
            }
        }
        Task::Pack { elf, out } => {
            let app = match elf {
                Some(path) => path,
                None => cargo::build(fw, true, false, opts)?.0,
            };
            let out = match out {
                Some(path) => path,
                None => cargo::root()?
                    .join("target/pack")
                    .join(format!("{}.slot.bin", fw.app)),
            };
            pack::run(&app, &out)?;
        }
        Task::Verify { image } => {
            let header = slot_image::verify(&fs::read(image)?, &flash_map::SLOT_LAYOUT)?;
            println!("mb3 length={} CRC={:#010x}", header.len, header.crc);
        }
        Task::Faults => {
            let (app, _) = cargo::build(fw, true, false, opts)?;
            let brake = sim::build_variant(opts, "sim,fan-brake", "target/sim-fan-brake")?;
            for elf in [app, brake] {
                let bytes = fs::read(&elf).with_context(|| format!("read {}", elf.display()))?;
                faults::check(&bytes)?;
                startup::check(&bytes)?;
                println!("fault vectors checked: {}", elf.display());
            }
        }
        Task::Fmt { check } => {
            let mut a = vec!["fmt", "--all"];
            if check {
                a.extend(["--", "--check"]);
            }
            cargo::run(&a, opts)?;
        }
        Task::Lint => {
            cargo::run(
                &[
                    "clippy",
                    "--workspace",
                    "--exclude",
                    fw.app,
                    "--exclude",
                    fw.boot,
                    "--exclude",
                    fw.board,
                    "--all-targets",
                    "--",
                    "-D",
                    "warnings",
                ],
                opts,
            )?;
            cargo::run(
                &[
                    "clippy",
                    "-p",
                    fw.board,
                    "--target",
                    cargo::TARGET,
                    "--features",
                    "sim",
                    "--target-dir",
                    "target/sim",
                    "--",
                    "-D",
                    "warnings",
                ],
                opts,
            )?;
            for package in [fw.board, fw.app, fw.boot] {
                let mut a = vec!["clippy", "-p", package, "--target", cargo::TARGET];
                if package == fw.board {
                    a.extend(["--features", "hal"]);
                }
                a.extend(["--", "-D", "warnings"]);
                cargo::run(&a, opts)?;
            }
            for features in [
                "sim",
                "sim,sim-params-unknown",
                "sim,fan-brake",
                "sim,fan-brake,mutant-brake-not-asserted",
                "rtt,fan-brake",
                "sim,mutant-deadline-ungated",
                "sim,mutant-deadline-fed-by-tick",
                "sim,mutant-deadline-irq-ignored",
                "sim,mutant-door-ignored",
                "sim,mutant-stall-ignored",
                "sim,mutant-tach-dropped",
            ] {
                cargo::run(
                    &[
                        "clippy",
                        "-p",
                        fw.app,
                        "--target",
                        cargo::TARGET,
                        "--no-default-features",
                        "--features",
                        features,
                        "--",
                        "-D",
                        "warnings",
                    ],
                    opts,
                )?;
            }
            variants::check(opts)?;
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
                    "--features",
                    "panel-service/products",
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
                    fw.board,
                    "--no-default-features",
                ],
                opts,
            )?;
            cargo::run(&["test", "-p", fw.board, "--features", "fan-brake"], opts)?;
        }
        Task::Sim {
            transfer,
            cortexsim,
            args,
        } => {
            anyhow::ensure!(transfer.is_none(), "--transfer requires a family board");
            if cortexsim {
                cortexsim::run(opts, &args)?;
            } else {
                sim::run(opts, &args)?;
            }
        }
        Task::SimMutants {
            only,
            shard,
            cortexsim: true,
        } => cortexsim::mutants(opts, &sim::cases(only.as_deref(), shard.as_deref())?)?,
        Task::SimMutants { only, shard, .. } => {
            sim::mutants(opts, only.as_deref(), shard.as_deref())?
        }
    }
    Ok(())
}
