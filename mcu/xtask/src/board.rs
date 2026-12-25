//! Select a single host-side build graph per model.
use anyhow::Result;
use clap::ValueEnum;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Board {
    #[default]
    Mb3,
    Meb1,
    Mb5,
    Mb5a,
    Vb4,
    Za1,
}

#[derive(Clone, Copy)]
pub struct Firmware {
    pub board: &'static str,
    pub app: &'static str,
}

pub const MB3: Firmware = Firmware {
    board: "board-3h",
    app: "app-3h",
};

impl Board {
    pub const ALL: [Self; 6] = [
        Self::Mb3,
        Self::Meb1,
        Self::Mb5,
        Self::Mb5a,
        Self::Vb4,
        Self::Za1,
    ];

    pub fn lint(self, opts: crate::cargo::CargoOpts) -> Result<()> {
        let packages: &[(&str, Option<&str>)] = match self {
            Self::Mb3 => &[(MB3.board, Some("hal")), (MB3.app, None)],
            other => &[("app-purifier", Some(other.program()))],
        };
        for (package, feature) in packages {
            let mut args = vec!["clippy", "-p", package, "--target", crate::cargo::TARGET];
            args.extend(feature.iter().flat_map(|f| ["--features", f]));
            args.extend(["--", "-D", "warnings"]);
            crate::cargo::run(&args, opts)?;
        }
        Ok(())
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Mb3 => "mb3",
            Self::Meb1 => "meb1",
            Self::Mb5 => "mb5",
            Self::Mb5a => "mb5a",
            Self::Vb4 => "vb4",
            Self::Za1 => "za1",
        }
    }
    /// The program of the board, also the name of its Cargo feature. 4, 4 Pro and
    /// Smartmi share one, Elite and the 4 with an STM32 another.
    pub fn program(self) -> &'static str {
        match self {
            Self::Mb5 | Self::Vb4 | Self::Za1 => "gd32",
            Self::Meb1 | Self::Mb5a => "f412",
            Self::Mb3 => "mb3",
        }
    }
    pub const fn product(self) -> Option<slot_image::product::Target> {
        use slot_image::product::Target;
        Some(match self {
            Self::Mb3 => return None,
            Self::Meb1 => Target::Meb1,
            Self::Mb5 => Target::Mb5,
            Self::Mb5a => Target::Mb5a,
            Self::Vb4 => Target::Vb4,
            Self::Za1 => Target::Za1,
        })
    }
    /// Name of the packed file, the only one that is simulated and released.
    pub fn file(self) -> String {
        match self {
            Self::Mb3 => format!("{}.slot.bin", MB3.app),
            other => format!("{}.bin", other.id()),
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
            assert_eq!(b.product().is_none(), *b == Board::Mb3);
            if let Some(t) = b.product() {
                assert_eq!(t.id(), b.id());
            }
            assert_eq!(Some(*b), Board::from_str(b.id(), false).ok());
        }
    }
}
