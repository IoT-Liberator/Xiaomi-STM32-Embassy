//! Persistent settings for all purifier models.
//!
//! - `layout/` selects the OLED marker, addresses and writable fields.
//! - `sync.rs` reconciles pending OLED changes with verified bytes. Its
//!   concurrent writers require atomic read-modify-write instructions.
//! - [`segmented`] uses a single polled owner on Cortex-M0. Only complete,
//!   verified settings records may be updated.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(target_has_atomic = "32")]
pub mod layout;
pub mod segmented;
#[cfg(target_has_atomic = "32")]
mod sync;

#[cfg(target_has_atomic = "32")]
pub use sync::{Codec, Field, Storage, Sync};
