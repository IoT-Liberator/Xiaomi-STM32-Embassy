//! One application, built with exactly one board feature.
use crate::cargo::{self, CargoOpts, TARGET};
use anyhow::Result;
pub use purifier_models::Model as Board;

pub const APP: &str = "purifier";
const BOARDS: &str = "purifier-boards";

pub fn lint(board: Board, opts: CargoOpts) -> Result<()> {
    for package in [BOARDS, APP] {
        cargo::run(
            &[
                "clippy",
                "-p",
                package,
                "--target",
                TARGET,
                "--features",
                if package == BOARDS {
                    board.hardware().reference().id()
                } else {
                    board.id()
                },
                "--",
                "-D",
                "warnings",
            ],
            opts,
        )?;
    }
    Ok(())
}

pub fn check(board: Board, opts: CargoOpts) -> Result<()> {
    cargo::run(
        &[
            "check",
            "-p",
            BOARDS,
            "--target",
            TARGET,
            "--features",
            board.hardware().reference().id(),
        ],
        opts,
    )
}

/// Name of the packed file.
pub fn file(board: Board) -> String {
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
