//! Purifier build adapter. Resolve the product, physical wiring, execution
//! dependencies and loader before passing the recipe to Cargo.
use crate::cargo::{self, CargoOpts};
use anyhow::Result;
pub use purifier_profiles::{Model, Target};

pub const APP: &str = "purifier";
const BOARDS: &str = "purifier-boards";

/// Keep the Cargo dependency graph in step with the selected assembly and loader.
/// The selector is passed separately. Several products can name
/// one wiring adapter without inheriting each other's entry mechanism.
pub fn features(product: &purifier_profiles::Product) -> String {
    use purifier_profiles::{boards::Routing, boot::Entry};
    let transport = match product.board.routing {
        Routing::Hal(_) => "board",
        Routing::Segment(_) => "segments",
    };
    let mut features = format!("{transport},{BOARDS}/wiring-{}", product.board.key);
    if matches!(product.loader.handoff(), Some((Entry::Reset, _))) {
        features.push_str(",direct-reset");
    }
    features
}

pub const fn target(selection: Target) -> &'static str {
    selection.processor().architecture.target()
}

pub fn build(selection: Target, opts: CargoOpts) -> Result<std::path::PathBuf> {
    cargo::Firmware {
        package: APP,
        selector: selection.id(),
        target: target(selection),
        features: &features(selection.product()),
    }
    .build(opts)
}

pub fn lint(board: Target, opts: CargoOpts) -> Result<()> {
    let selection = features(board.product());
    let mut args = vec![
        "clippy",
        "-p",
        APP,
        "--target",
        target(board),
        "--features",
        &selection,
    ];
    if board.hal_binding().is_some() {
        args.extend(["-p", BOARDS]);
    }
    args.extend(["--", "-D", "warnings"]);
    cargo::invoke(&args, opts, Some(board.id()))
}

pub fn check(board: Target, opts: CargoOpts) -> Result<()> {
    cargo::invoke(
        &[
            "check",
            "-p",
            APP,
            "--target",
            target(board),
            "--features",
            &features(board.product()),
        ],
        opts,
        Some(board.id()),
    )
}

/// Name of the packed file.
pub fn file(board: Target) -> String {
    format!("{}.bin", board.id())
}

/// The ESP32 local signing procedure in the radio build guide takes this path
/// from the default pack directory. Its simulator passes the same name via --out.
pub fn companion_alias(board: Target) -> Option<&'static str> {
    (board == Target::Buffered(Model::Mb3)).then_some("app-3h.slot.bin")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wiring_and_startup_follow_independent_declarations() {
        use purifier_profiles::{
            Product,
            catalogue::{mb3, meb1},
        };
        assert_eq!(
            features(&mb3::PRODUCT),
            "board,purifier-boards/wiring-ac-m6-b01"
        );
        let alternate = Product {
            loader: meb1::PRODUCT.loader,
            ..mb3::PRODUCT
        };
        assert_eq!(
            features(&alternate),
            "board,purifier-boards/wiring-ac-m6-b01,direct-reset"
        );
        let other = Product {
            board: mb3::PRODUCT.board,
            ..meb1::PRODUCT
        };
        assert_eq!(
            features(&other),
            "board,purifier-boards/wiring-ac-m6-b01,direct-reset"
        );
    }

    #[test]
    fn changing_control_wakes_does_not_replace_the_peripherals() {
        use purifier_profiles::{Product, catalogue::mb3};
        let alternate = Product {
            execution: appliance::Execution::Cooperative,
            ..mb3::PRODUCT
        };
        assert_eq!(features(&alternate), features(&mb3::PRODUCT));
    }

    #[test]
    fn board_names_round_trip() {
        for board in Model::ALL {
            assert_eq!(board.id().parse(), Ok(board));
        }
    }

    #[test]
    fn companion_alias_only_names_the_expected_native_image() {
        let aliases: Vec<_> = Target::all()
            .filter_map(|t| companion_alias(t).map(|name| (file(t), name)))
            .collect();
        assert_eq!(aliases, [("mb3.bin".to_owned(), "app-3h.slot.bin")]);
    }
}
