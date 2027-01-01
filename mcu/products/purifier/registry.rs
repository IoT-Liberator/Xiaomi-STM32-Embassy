//! Add a purifier built from supported components.
//!
//! 1. Declare the product in `mcu/products/purifier/<id>/mod.rs`. Choose
//!    its board, loader, protocol, application and execution schedule.
//! 2. Add `Variant => id` below. This completes firmware registration.
//!    Run `sim/cortexsim/component_trial.sh` to exercise this two-edit path.
//!
//! Existing hardware, both adapters
//!
//! - Buffered products bind the selected HAL assembly in
//!   mcu/boards/purifier-boards/src/board/mod.rs.
//! - Register products use Numeric::SELECTED_BOARD in
//!   mcu/apps/purifier/src/numeric.rs. The named boards in
//!   mcu/boards/purifier-boards/src/fixtures.rs are for host tests only.
//! - A new PCB adds its schematic, one row in the assemblies! list in
//!   mcu/boards/purifier/mod.rs and one wiring-<key> feature in this
//!   crate's Cargo.toml. That same row generates the module export and
//!   any typed HAL selector. An existing PCB requires none of these edits.
//! - Check the actual adapter limits before moving a component. The board
//!   module declares BUFFERED_I2C_CAPACITY. Its segment_pins.rs requires
//!   one owner per controller. resources.rs explains the fixed safety routes.
//!
//! What follows automatically
//!
//! - catalogue.rs and selectors.rs consume these rows. The board routing
//!   selects the I/O adapter. The product chooses the schedule separately.
//! - selection.rs and mcu/xtask/src/board.rs select the ARM module, existing
//!   wiring and entry features. No Cargo or HAL edits for a reused board.
//! - CI enumerates products with `cargo xtask catalogue`. Development builds,
//!   ELF collection and virtual assembly follow the same registry.
//!
//! Independent evidence to supply for a new identity
//!
//! - Under sim/cortexsim, record the wiring reference in wiring_reference.rs
//!   and the expected identity in tests/harness/profile.rs. Check the image
//!   against it in tests/harness/image.rs. Use examples/check_elf.rs for
//!   register expectations. Never derive reference values from this list.
//!   Check virtual output capacity in assembly/topology/declarations.rs
//!   (Outputs) when adding physical outputs.
//! - Check the scenario capabilities in mcu/xtask/src/sim.rs against the
//!   independent cases in sim/cortexsim/tests and sim/cortexsim/defects.
//!
//! Separate decisions, outside build registration
//!
//! - An authorized OEM reference requires sim/comparison/purifiers.txt and
//!   the independent selector and expectations in sim/comparison/purifiers.
//! - Distribution requires an assigned kind in mcu/xtask/src/package.rs
//!   and separate eligibility in mcu/xtask/src/release.rs.
//!
//! See docs/development/source-map.md#adding-a-purifier for the linked checklist.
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
