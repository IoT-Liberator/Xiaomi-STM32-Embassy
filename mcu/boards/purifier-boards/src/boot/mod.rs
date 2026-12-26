//! Boot records, reset diagnostics and firmware updates.
//!
//! The loader determines where a reset leaves the attempt record and how
//! an update is requested. All boards follow the policy in `purifier_core::boot`.
//!
//! - 3H uses reserved RAM and a flash slot. Host tools also read its layout.
//! - Elite, 4, 4 Pro and Smartmi use backup registers. Elite receives the
//!   file itself. The others set a page mark and reset into their loader.
//!
//! `mcu/apps/purifier/src/runtime/update.rs` selects the outgoing path.
//! The 3H handover runs in `update_entry.rs` (`sim/cortexsim/tests/update/slot_flag.rs`).
//! Elite receives in `receive.rs` (`sim/cortexsim/tests/update/receiver.rs`). `loader.rs` writes
//! the page mark on the other three boards. `handoff.rs` handles startup on 3H.

#[cfg(feature = "hal")]
mod flash;
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
mod identity;
#[cfg(feature = "backup-registers")]
pub use identity::program;
#[cfg(feature = "hal")]
pub use identity::{take_reset_cause, unique_id};

#[cfg(not(feature = "backup-registers"))]
#[allow(unsafe_code)]
pub mod boot_attempt;
#[cfg(not(feature = "backup-registers"))]
pub mod flash_map;
#[cfg(not(feature = "backup-registers"))]
#[allow(unsafe_code)]
pub mod handoff;
#[cfg(not(feature = "backup-registers"))]
#[allow(unsafe_code)]
pub mod update_entry;

#[cfg(feature = "backup-registers")]
#[allow(unsafe_code)]
pub mod start;
#[cfg(feature = "backup-registers")]
pub use start as boot_attempt;
#[cfg(all(feature = "backup-registers", not(feature = "meb1")))]
#[allow(unsafe_code)]
pub mod loader;
#[cfg(feature = "meb1")]
#[allow(unsafe_code)]
pub mod receive;
