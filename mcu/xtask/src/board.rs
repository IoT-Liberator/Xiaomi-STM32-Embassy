//! One application, built with exactly one board feature.
use crate::cargo::{self, CargoOpts};
use anyhow::Result;
pub use purifier_models::{Model as Board, Target};

pub const APP: &str = "purifier";
const BOARDS: &str = "purifier-boards";

pub fn lint(board: Target, opts: CargoOpts) -> Result<()> {
    let mut args = vec![
        "clippy",
        "-p",
        APP,
        "--target",
        cargo::target(board),
        "--features",
        board.id(),
    ];
    if let Some(hw) = board.oled_hardware() {
        args.extend(["-p", BOARDS, "--features"]);
        let wiring = format!("{BOARDS}/{}", hw.reference().id());
        args.push(&wiring);
        args.extend(["--", "-D", "warnings"]);
        return cargo::run(&args, opts);
    }
    args.extend(["--", "-D", "warnings"]);
    cargo::run(&args, opts)
}

pub fn check(board: Target, opts: CargoOpts) -> Result<()> {
    let (package, feature) = match board.oled_hardware() {
        Some(hw) => (BOARDS, hw.reference().id()),
        None => (APP, board.id()),
    };
    cargo::run(
        &[
            "check",
            "-p",
            package,
            "--target",
            cargo::target(board),
            "--features",
            feature,
        ],
        opts,
    )
}

/// Name of the packed file.
pub fn file(board: Target) -> String {
    format!("{}.bin", board.id())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn board_names_round_trip() {
        for board in Board::ALL {
            assert_eq!(board.id().parse(), Ok(board));
        }
    }
}
