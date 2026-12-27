//! Persistent settings for all purifier models.
//!
//! - [`layout::Layout`] selects the marker, addresses and writable fields from
//!   the hardware profile. [`layout::Stored`] converts fields to settings.
//! - [`Storage`] in `sync.rs` reconciles pending changes with verified bytes.
//!   The application owns the bus and decides when to load or flush.
//! - The `drv-ee24` driver performs I²C transfers and enforces page boundaries.
#![no_std]
#![forbid(unsafe_code)]

pub mod layout;
mod sync;

pub use sync::{Codec, Field, Storage, Sync};
