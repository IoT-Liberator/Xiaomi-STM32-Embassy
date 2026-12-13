//! Workspace development commands.
mod cargo;
mod faults;
mod pack;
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
    /// Pack the application ELF for the stock bootloader.
    Pack {
        /// Use an existing ELF instead of building.
        #[arg(long)]
        elf: Option<std::path::PathBuf>,
        /// Output slot image path.
        #[arg(long)]
        out: Option<std::path::PathBuf>,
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
    /// Run the Renode simulation suites.
    Sim {
        /// Extra arguments passed to renode-test after `--`.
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
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    let opts = cargo::CargoOpts {
        offline: args.offline || env::var("XTASK_OFFLINE").is_ok_and(|v| v == "1"),
        locked: args.locked || env::var("XTASK_LOCKED").is_ok_and(|v| v == "1"),
    };
    match args.command {
        Task::Build { release, sim } => {
            let (app, boot) = cargo::build(release, sim, opts)?;
            println!("{}", app.display());
            if let Some(boot) = boot {
                println!("{}", boot.display());
            }
        }
        Task::Size { budget_kib } => {
            let (app, boot) = cargo::build(true, false, opts)?;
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
                None => cargo::build(true, false, opts)?.0,
            };
            let out = match out {
                Some(path) => path,
                None => cargo::root()?.join("target/pack/app-3h.slot.bin"),
            };
            pack::run(&app, &out)?;
        }
        Task::Faults => {
            let (app, _) = cargo::build(true, false, opts)?;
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
                    "app-3h",
                    "--exclude",
                    "boot-3h",
                    "--exclude",
                    "board-3h",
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
                    "board-3h",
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
            for package in ["board-3h", "app-3h", "boot-3h"] {
                let mut a = vec!["clippy", "-p", package, "--target", cargo::TARGET];
                if package == "board-3h" {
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
                        "app-3h",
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
                    "eeprom-3h",
                    "-p",
                    "drv-pms",
                    "-p",
                    "drv-sht3x",
                    "-p",
                    "drv-clrc663",
                    "-p",
                    "drv-ee24",
                    "-p",
                    "drv-ssd1327",
                    "-p",
                    "ui-3h",
                    "-p",
                    "miio-device",
                    "-p",
                    "purifier-core",
                    "-p",
                    "link-service",
                    "-p",
                    "slot-image",
                    "-p",
                    "xtask",
                    "-p",
                    "board-3h",
                    "--no-default-features",
                ],
                opts,
            )?;
            cargo::run(&["test", "-p", "board-3h", "--features", "fan-brake"], opts)?;
        }
        Task::Sim { args } => sim::run(opts, &args)?,
        Task::SimMutants { only, shard } => sim::mutants(opts, only.as_deref(), shard.as_deref())?,
    }
    Ok(())
}
