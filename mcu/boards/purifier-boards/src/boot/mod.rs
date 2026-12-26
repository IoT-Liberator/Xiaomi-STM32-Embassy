//! Boot records, reset diagnostics and firmware updates.
//!
//! The loader determines where a reset leaves the attempt record and how
//! an update is requested. All boards follow the policy in purifier_core::boot.
//!
//! - 3H uses reserved RAM and a flash slot. Host tools also read its layout.
//! - Elite, 4, 4 Pro and Smartmi use backup registers. Elite receives the
//!   file itself. The others set a page mark and reset into their loader.

#[cfg(feature = "hal")]
mod flash;
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
mod identity;
#[cfg(feature = "ports")]
pub use identity::program;
#[cfg(feature = "hal")]
pub use identity::{take_reset_cause, unique_id};

#[cfg(not(feature = "ports"))]
#[allow(unsafe_code)]
pub mod boot_attempt;
#[cfg(not(feature = "ports"))]
pub mod flash_map;
#[cfg(not(feature = "ports"))]
#[allow(unsafe_code)]
pub mod handoff;
#[cfg(not(feature = "ports"))]
#[allow(unsafe_code)]
pub mod update_entry;

#[cfg(feature = "ports")]
#[allow(unsafe_code)]
pub mod start;
#[cfg(feature = "ports")]
pub use start as boot_attempt;
#[cfg(all(feature = "ports", not(feature = "meb1")))]
#[allow(unsafe_code)]
pub mod loader;
#[cfg(feature = "meb1")]
#[allow(unsafe_code)]
pub mod receive;
