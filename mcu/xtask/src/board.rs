//! A host-side catalog. A probe cannot inherit the 3H linker or packer.
use anyhow::{Result, bail};
use clap::ValueEnum;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Board {
    #[default]
    Mb3,
    Meb1,
    Mb5,
    Vb4,
    Za1,
}

#[derive(Clone, Copy)]
pub struct Firmware {
    pub board: &'static str,
    pub app: &'static str,
    pub boot: &'static str,
}

pub const MB3: Firmware = Firmware {
    board: "board-3h",
    app: "app-3h",
    boot: "boot-3h",
};

impl Board {
    pub fn id(self) -> &'static str {
        match self {
            Self::Mb3 => "mb3",
            Self::Meb1 => "meb1",
            Self::Mb5 => "mb5",
            Self::Vb4 => "vb4",
            Self::Za1 => "za1",
        }
    }
    pub fn firmware(self) -> Result<Firmware> {
        match self {
            Self::Mb3 => Ok(MB3),
            other => bail!("{} has a pin probe only. Use check-board.", other.id()),
        }
    }
    pub fn check(self, opts: crate::cargo::CargoOpts) -> Result<()> {
        let (pkg, features) = match self {
            Self::Mb3 => (MB3.board, "hal"),
            other => ("pin-probe", other.id()),
        };
        crate::cargo::run(
            &[
                "check",
                "-p",
                pkg,
                "--target",
                crate::cargo::TARGET,
                "--no-default-features",
                "--features",
                features,
            ],
            opts,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn probes_have_no_3h_artifacts() {
        for b in Board::value_variants() {
            assert_eq!(b.firmware().is_ok(), *b == Board::Mb3);
            assert_eq!(Some(*b), Board::from_str(b.id(), false).ok());
        }
    }
}
