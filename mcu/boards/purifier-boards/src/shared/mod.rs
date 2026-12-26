//! Hardware services used by both the 3H tasks and the Ports control loop.
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub mod critical;
#[cfg(feature = "hal")]
pub mod debug_halt;
#[cfg(feature = "hal")]
pub mod i2c;
#[cfg(feature = "hal")]
mod oled;
#[cfg(feature = "hal")]
pub use oled::{Oled, TransferError};
pub mod sup_tick;
