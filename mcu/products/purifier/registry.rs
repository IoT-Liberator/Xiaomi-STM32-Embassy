//! Register a purifier here. Each row gives the variant and product directory.
//!
//! Choose the I/O group from the board's Routing in boards/purifier/mod.rs.
//! - Hal: buffered peripheral handles (BufferedModel in selectors.rs).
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
            buffered_io:
                Mb3 => mb3,
                Meb1 => meb1,
                Mb5 => mb5,
                Vb4 => vb4,
                Za1 => za1,
            ;
            polled_io:
                Mb4 => mb4,
                Mb4a => mb4a,
                Rmb1 => rmb1,
        }
    };
}
pub(crate) use products;
