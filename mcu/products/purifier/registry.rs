//! Register a purifier here. Each row gives the variant and product directory.
//!
//! The declared board routing determines the I/O adapter.
//!
//! The product's mod.rs alone chooses Execution. A buffered board may run
//! either schedule, as exercised by sim/cortexsim/configuration_trial.sh.
//!
//! Firmware registration for existing components:
//! - Write <id>/mod.rs and add its row below. This is the entire build
//!   registration. catalogue.rs and selectors.rs consume this same list.
//!   sim/cortexsim/component_trial.sh builds each assembly under a new ID.
//! - xtask/src/board.rs resolves existing wiring and reset features.
//!   The Cargo manifests describe dependencies, not product membership.
//!   selection.rs passes the chosen identity through to the ARM build.
//!   No application, driver or linker changes are needed for existing parts.
//!
//! Independent validation and distribution:
//! See docs/development/source-map.md#adding-a-purifier for the linked checklist.
//! - The simulator must be able to catch a wiring error in this catalogue.
//!   Add independent pin and peripheral expectations in sim/cortexsim/
//!   wiring_reference.rs. This checks an automatically registered assembly.
//!   Select the independent image reference in sim/cortexsim/tests/harness/
//!   profile.rs and image.rs. See mcu/xtask/src/sim.rs for scenario coverage.
//! - The CI workflows use cargo xtask catalogue for ordinary builds, ELF
//!   collection and simulation membership. Development images are collected
//!   by mcu/xtask/src/artifacts.rs. A new PCB has separate physical routes
//!   and a single wiring feature in this crate. See boards/purifier/mod.rs and selectors.rs.
//! - Add OEM comparison inputs to sim/comparison/purifiers.txt only with
//!   an authorized, pinned reference and independent expectations.
//! - The separate distribution allowlist and signed kinds live in
//!   xtask/src/release.rs and package.rs. Never infer them from a board.
macro_rules! products {
    ($consumer:ident) => {
        $consumer! {
            Mb3 => mb3,
            Meb1 => meb1,
            Mb5 => mb5,
            Vb4 => vb4,
            Za1 => za1,
            Mb4 => mb4,
            Mb4a => mb4a,
            Rmb1 => rmb1,
        }
    };
}
pub(crate) use products;
