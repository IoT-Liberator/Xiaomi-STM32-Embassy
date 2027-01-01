//! Purifier build adapter. Resolve the product, physical wiring, execution
//! dependencies and loader before passing the recipe to Cargo.
use crate::cargo::{self, CargoOpts, Selection};
use anyhow::Result;
pub use purifier_profiles::{BufferedModel, Target};

pub const APP: &str = "purifier";
pub(crate) const PRODUCT_SELECTOR: &str = "PURIFIER_PRODUCT";
const BOARDS: &str = "purifier-boards";

/// Keep the Cargo dependency graph in step with the selected assembly and loader.
/// The selector is passed separately. Several products can name
/// one wiring adapter without inheriting each other's entry mechanism.
pub fn features(product: &purifier_profiles::Product) -> String {
    use purifier_profiles::{boards::Routing, boot::Entry};
    let transport = match product.board.routing {
        Routing::Hal(..) => "board",
        Routing::Segment(_) => "segments",
    };
    let mut features = format!("{transport},purifier-profiles/wiring-{}", product.board.key);
    if let Some(schematic) = product.board.schematic() {
        let map = product.board.processor.hal.to_string().to_ascii_lowercase();
        features.push_str(&format!(
            ",{BOARDS}/ports,{BOARDS}/map-{map},{BOARDS}/timebase-tim{}",
            schematic.timebase
        ));
    }
    if matches!(product.loader.handoff(), Some((Entry::Reset, _))) {
        features.push_str(",direct-reset");
    }
    features
}

pub const fn target(selection: Target) -> &'static str {
    selection.processor().architecture.target()
}

fn select(target: Target) -> Selection<'static> {
    Selection {
        variable: PRODUCT_SELECTOR,
        value: target.id(),
    }
}

pub fn build(selection: Target, opts: CargoOpts) -> Result<std::path::PathBuf> {
    cargo::Firmware {
        package: APP,
        selector: select(selection),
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
    cargo::invoke(&args, opts, Some(select(board)))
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
        Some(select(board)),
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
    fn wiring_and_startup_follow_independent_declarations() {
        use purifier_profiles::{
            Product,
            catalogue::{mb3, meb1},
        };
        assert_eq!(
            features(&mb3::PRODUCT),
            "board,purifier-profiles/wiring-ac-m6-b01,purifier-boards/ports,purifier-boards/map-stm32f412re,purifier-boards/timebase-tim2"
        );
        let alternate = Product {
            loader: meb1::PRODUCT.loader,
            ..mb3::PRODUCT
        };
        assert_eq!(
            features(&alternate),
            "board,purifier-profiles/wiring-ac-m6-b01,purifier-boards/ports,purifier-boards/map-stm32f412re,purifier-boards/timebase-tim2,direct-reset"
        );
        let other = Product {
            board: mb3::PRODUCT.board,
            ..meb1::PRODUCT
        };
        assert_eq!(
            features(&other),
            "board,purifier-profiles/wiring-ac-m6-b01,purifier-boards/ports,purifier-boards/map-stm32f412re,purifier-boards/timebase-tim2,direct-reset"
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
        for board in BufferedModel::all() {
            assert_eq!(board.id().parse(), Ok(board));
        }
    }
}
