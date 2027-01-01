//! Product selectors grouped by their typed input adapter. The build reads the same
//! list as the firmware. Each entry names a variant, module, selector and file.
//! Buffered and numeric select the Model and SegmentBoard input bindings in selectors.rs.
//! Each product declares its own execution strategy and display in mod.rs.
//!
//! Adding a product made of supported parts:
//! - Write <id>/mod.rs and add its row below. This is the entire build
//!   registration. catalogue.rs and selectors.rs consume this same list.
//! - xtask/src/board.rs resolves existing wiring and reset features.
//!   The Cargo manifests describe dependencies, not product membership.
//!   selection.rs passes the chosen identity through to the ARM build.
//!   No application, driver or linker changes are needed for existing parts.
//! - Register independent expectations under sim/cortexsim/tests/harness
//!   and scenarios in xtask/src/sim.rs. For a real product, review the
//!   .github/workflows/{rust,cortexsim}.yml matrices and ELF upload paths.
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
            numeric:
                Mb4 => mb4 "mb4" "mb4/mod.rs",
                Mb4a => mb4a "mb4a" "mb4a/mod.rs",
                Rmb1 => rmb1 "rmb1" "rmb1/mod.rs",
        }
    };
}
pub(crate) use products;
