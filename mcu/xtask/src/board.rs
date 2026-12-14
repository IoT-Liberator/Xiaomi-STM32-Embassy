//! Select a single host-side build graph per model.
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
    pub const fn product(self) -> Option<slot_image::product::Target> {
        use slot_image::product::Target;
        Some(match self {
            Self::Mb3 => return None,
            Self::Meb1 => Target::Meb1,
            Self::Mb5 => Target::Mb5,
            Self::Vb4 => Target::Vb4,
            Self::Za1 => Target::Za1,
        })
    }
    pub fn firmware(self) -> Result<Firmware> {
        match self {
            Self::Mb3 => Ok(MB3),
            other => bail!("{} uses a separate emulator image.", other.id()),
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
    fn product_maps_do_not_inherit_the_3h_packer() {
        for b in Board::value_variants() {
            assert_eq!(b.firmware().is_ok(), *b == Board::Mb3);
            if let Some(t) = b.product() {
                assert_eq!(t.id(), b.id());
            }
            assert_eq!(Some(*b), Board::from_str(b.id(), false).ok());
        }
    }
}
