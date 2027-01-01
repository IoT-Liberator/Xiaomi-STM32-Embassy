//! EEPROM layout, programming and readback for purifier settings.
//! The controller in purifier-core/src/controller.rs owns boot precedence.
//! A verified value may restore only a preference still untouched by input.
//!
//! - `layout/` selects the image marker, addresses and writable fields.
//! - `sync.rs` reconciles pending record changes with verified bytes. Its
//!   concurrent writers require atomic read-modify-write instructions.
//! - [`sparse`] checks individual records through a nonblocking port. Both
//!   the polled and the shared-bus adapters use the same state machine.
#![no_std]
#![forbid(unsafe_code)]

#[cfg(target_has_atomic = "32")]
pub mod layout;
pub mod sparse;
#[cfg(target_has_atomic = "32")]
mod sync;

#[cfg(target_has_atomic = "32")]
pub use sync::{Codec, Field, Storage, Sync};
