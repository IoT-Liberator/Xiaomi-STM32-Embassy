//! The scenarios of sim/cortexsim, run on the packed file of a board.
use crate::{board::Board, cargo::CargoOpts};
use anyhow::{Context, Result, bail, ensure};
use slot_image::product::Target;
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

/// The tests of one board, all of them unless `suite` names a file. Without
/// `file` the scenarios run the program inside the ELF.
pub fn command(
    board: Board,
    elf: &Path,
    file: Option<&Path>,
    suite: Option<&str>,
) -> Result<Command> {
    let mut c = Command::new("cargo");
    c.current_dir(crate::cargo::root()?.join("../sim/cortexsim"))
        .args(["test", "--release", "--locked", "--no-fail-fast"]);
    // This crate has its own workspace and builds for the host.
    c.env_remove("CARGO_TARGET_DIR")
        .env_remove("RUSTFLAGS")
        .env_remove("SIM_FILE")
        .env("RUST_BACKTRACE", "0")
        .env("SIM_BOARD", board.id())
        .env("SIM_VERSION", env!("CARGO_PKG_VERSION"))
        .env("SIM_ELF", fs::canonicalize(elf)?);
    if let Some(file) = file {
        c.env("SIM_FILE", fs::canonicalize(file)?);
    }
    match (suite, board.product()) {
        (Some(suite), _) => {
            c.args(["--test", suite]);
        }
        (None, None | Some(Target::Mb3)) => {}
        (None, Some(t)) => {
            c.args([
                "--test",
                "functions",
                "--test",
                "products",
                "--test",
                "restart",
                "--test",
                "one",
            ]);
            match t {
                Target::Vb4 => drop(c.args(["--test", "pro"])),
                Target::Meb1 => drop(c.args(["--test", "elite"])),
                _ => {}
            }
        }
    }
    Ok(c)
}

pub fn run(board: Board, transfer: Option<&Path>, args: &[String], opts: CargoOpts) -> Result<()> {
    let (elf, file) = crate::pack::build(board, None, opts)?;
    if let Some(received) = transfer {
        ensure!(
            fs::read(received)? == fs::read(&file)?,
            "transfer differs from the packed file"
        );
    }
    let Output { status, stdout, .. } = {
        let mut c = command(board, &elf, Some(&file), None)?;
        c.args(args)
            .stderr(std::process::Stdio::inherit())
            .output()
            .context("run the CortexSim scenarios")?
    };
    let text = String::from_utf8_lossy(&stdout);
    print!("{text}");
    ensure!(status.success(), "{} simulation failed", board.id());
    // The board is chosen by name: a wrong one would run nothing and pass.
    if args.is_empty() {
        for first in match board.product() {
            None | Some(Target::Mb3) => vec![
                "boots_from_the_primary_slot".to_owned(),
                "every_function_is_as_the_table_says".to_owned(),
            ],
            Some(Target::Vb4) => vec![
                "every_function_is_as_the_table_says".to_owned(),
                "vb4::board_boots_and_exchanges_miio".to_owned(),
                "vb4_marks_a_good_start".to_owned(),
            ],
            Some(t) => vec![
                "every_function_is_as_the_table_says".to_owned(),
                format!("{}::board_boots_and_exchanges_miio", t.id()),
            ],
        } {
            if !text.contains(&format!("test {first} ... ok")) {
                bail!("{first} did not run");
            }
        }
    }
    Ok(())
}
