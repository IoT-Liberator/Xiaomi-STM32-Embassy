//! Register a purifier here. Each row gives the variant, module, selector and file.
//!
//! Choose the group from the board's Routing in boards/purifier/mod.rs.
//! - Hal: buffered peripheral handles (Model in selectors.rs).
//! - Segment: polled peripheral registers (PolledModel).
//!
//! The product's mod.rs alone chooses Execution. A buffered board may run
//! either schedule, as exercised by sim/cortexsim/configuration_trial.sh.
//!
//! Firmware registration for existing components:
//! - Write <id>/mod.rs and add its row below. This is the entire build
//!   registration. catalogue.rs and selectors.rs consume this same list.
//! - xtask/src/board.rs resolves existing wiring and reset features.
//!   The Cargo manifests describe dependencies, not product membership.
//!   selection.rs passes the chosen identity through to the ARM build.
//!   No application, driver or linker changes are needed for existing parts.
//!
//! Independent validation and distribution:
//! See docs/development/source-map.md#adding-a-purifier for the linked checklist.
//! - The simulator must be able to catch a wiring error in this catalogue.
//!   Check sim/cortexsim/tests/harness/{profile,image}.rs for the expected
//!   assembly and xtask/src/sim.rs for scenario coverage. For a real product,
//!   review .github/workflows/{rust,cortexsim}.yml and their ELF upload paths.
//!   xtask/src/artifacts.rs collects all registered development images.
//! - Add OEM comparison inputs to sim/comparison/purifiers.txt only with
//!   an authorized, pinned reference and independent expectations.
//! - The separate distribution allowlist and signed kinds live in
//!   xtask/src/release.rs and package.rs. Never infer them from a board.
macro_rules! products {
    ($consumer:ident) => {
        $consumer! {
            buffered:
                Mb3 => mb3 "mb3" "mb3/mod.rs",
                Meb1 => meb1 "meb1" "meb1/mod.rs",
                Mb5 => mb5 "mb5" "mb5/mod.rs",
                Vb4 => vb4 "vb4" "vb4/mod.rs",
                Za1 => za1 "za1" "za1/mod.rs",
            ;
            polled:
                Mb4 => mb4 "mb4" "mb4/mod.rs",
                Mb4a => mb4a "mb4a" "mb4a/mod.rs",
                Rmb1 => rmb1 "rmb1" "rmb1/mod.rs",
        }
    };
}
pub(crate) use products;
