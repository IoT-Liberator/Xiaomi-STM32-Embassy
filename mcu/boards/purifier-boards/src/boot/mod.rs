//! Boot records, reset diagnostics and firmware updates.
//!
//! retained_state/ stores latched faults, cancelled power and restart counts.
//! Target::boot() in products/purifier/boot.rs describes the
//! entry ABI, installed bytes and update receiver. The board independently
//! declares which memory keeps motor and fault history.
//! Buffered targets follow the same policy in purifier_core::boot.
//!
//! - 3H uses reserved RAM and a flash slot.
//! - Elite, 4, 4 Pro and Smartmi use backup registers. Elite receives the
//!   file itself. The others set a page mark and reset into their loader.
//!
//! `mcu/apps/purifier/src/runtime/update.rs` selects the outgoing path.
//! The 3H handover runs in `update_entry.rs` (`sim/cortexsim/tests/update/slot_flag.rs`).
//! Elite receives in `receive.rs` (`sim/cortexsim/tests/update/receiver.rs`). `loader.rs` writes
//! the page mark on the other three boards. `handoff.rs` handles startup on 3H.

#[cfg(any(all(test, not(feature = "hal")), loader_entry = "call"))]
#[allow(unsafe_code)]
pub mod call_record;
#[cfg(feature = "hal")]
mod flash;
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
mod identity;
#[cfg(feature = "hal")]
pub use identity::{installed_image, prepare_runtime, unique_id};

// Unit tests exercise the slot ABI without linking an embedded HAL.
#[cfg(any(all(test, not(feature = "hal")), slot_image))]
pub mod flash_map;
#[cfg(any(all(test, not(feature = "hal")), loader_entry = "call"))]
#[allow(unsafe_code)]
pub mod handoff;
#[cfg(update_receiver = "page_mark")]
#[allow(unsafe_code)]
pub mod loader;
#[cfg(update_receiver = "application")]
#[allow(unsafe_code)]
pub mod receive;
#[cfg(loader_entry = "reset")]
#[allow(unsafe_code)]
mod reset_entry;
pub mod retained_state;
#[cfg(any(all(test, not(feature = "hal")), slot_image))]
#[allow(unsafe_code)]
pub mod slot_identity;
#[cfg(any(all(test, not(feature = "hal")), update_receiver = "slot_flag"))]
#[allow(unsafe_code)]
pub mod update_entry;
