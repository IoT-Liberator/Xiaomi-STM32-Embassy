//! Values required by the called entry stubs and native header reader.
//! The application linker and host tools use the same resolved addresses.
pub use purifier_profiles::memory::Region;
use purifier_profiles::{Target, memory::MemoryLayout};

#[cfg(feature = "hal")]
const TARGET: Target = crate::board::ACTIVE_TARGET;
#[cfg(not(feature = "hal"))]
const TARGET: Target = Target::Buffered(purifier_profiles::Model::Mb3.expect_buffered());

/// Memory assigned to the boot attempt, fault and motor history records.
pub const LAYOUT: MemoryLayout = TARGET.memory();
/// Number of peripheral IRQs to mask during the handoff.
pub const EXTERNAL_IRQS: u32 = TARGET.processor().external_irqs;
/// Startup SRAM including the retained words at its upper end.
pub const RAM: Region = LAYOUT.ram;
/// RAM available to linker sections.
pub const LINKED_RAM_LEN: u32 = LAYOUT.stack_bank.len;
/// Caller vectors restored on a failed boot.
pub const BOOTLOADER: Region = TARGET.loader().caller().expect("missing caller vectors");
/// Update flag sector.
pub const MODE_FLAG: Region = TARGET.loader().mark().expect("missing slot flag");
/// Primary image slot, including the native header.
pub const PRIMARY_SLOT: Region = LAYOUT.application;
/// Length of the loader's header.
pub const APP_HEADER_LEN: u32 = TARGET.loader().header_bytes();
/// First vector table the caller selects.
pub const APP_BASE: u32 = LAYOUT.program.start;
/// Space reserved for the startup-only vector table.
pub const EARLY_VECTORS_LEN: u32 = LAYOUT.early.len;
/// Runtime vector table and code.
pub const RUNTIME_BASE: u32 = LAYOUT.runtime.start;
/// Header codec bounds, including the loader's original SP checks.
pub const SLOT_LAYOUT: slot_image::Layout = LAYOUT.slot();
/// Area for the complete received image.
pub const STAGING_SLOT: Region = TARGET.loader().staging().expect("missing slot staging");
/// Default release budget for the application, excluding the native header.
pub const APP_SIZE_BUDGET: u32 = 200 * 1024;
const _: () = assert!(APP_SIZE_BUDGET <= LAYOUT.program.len);
const _: () = assert!(
    BOOTLOADER.end() == MODE_FLAG.start
        && MODE_FLAG.end() == PRIMARY_SLOT.start
        && PRIMARY_SLOT.end() == STAGING_SLOT.start
);
