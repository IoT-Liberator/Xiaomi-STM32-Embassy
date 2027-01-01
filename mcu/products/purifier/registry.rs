//! Product selectors grouped by their typed input adapter. The build reads the same
//! list as the firmware. Each entry names a type variant, module and Cargo feature.
//!
//! Adding a product made of supported parts:
//! - Declare <id>/mod.rs and expose the module in catalogue.rs.
//! - Add one row below. Forward its identity feature in Cargo.toml,
//!   boards/purifier-boards/Cargo.toml, apps/purifier/Cargo.toml and, for
//!   artwork, crates/ui/Cargo.toml. The selected board supplies the wiring.
//! - xtask/src/board.rs derives the build. No new adapter or linker script.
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
            panels:
                Mb3 => mb3 "mb3",
                Meb1 => meb1 "meb1",
                Mb5 => mb5 "mb5",
                Vb4 => vb4 "vb4",
                Za1 => za1 "za1",
            ;
            segments:
                Mb4 => mb4 "mb4",
                Mb4a => mb4a "mb4a",
                Rmb1 => rmb1 "rmb1",
        }
    };
}
pub(crate) use products;
