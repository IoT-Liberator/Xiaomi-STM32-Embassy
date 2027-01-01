//! Peripheral implementations shared by the five boards. init.rs binds the pins.
//! Hardware variants live next to the operation they implement.

/// Timeout for a blocking I2C transaction, including recovery.
#[cfg(feature = "hal")]
pub const BUS_TIMEOUT_MS: u32 = 5;
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub mod critical;
#[cfg(feature = "hal")]
pub mod debug_halt;
#[cfg(feature = "oled")]
pub(crate) mod display;
#[cfg(feature = "hal")]
pub mod i2c;
#[cfg(feature = "hal")]
mod oled;
#[cfg(feature = "hal")]
pub use oled::{Oled, TransferError};
pub mod supervisor_timer;

#[cfg(any(
    feature = "wiring-meb1",
    feature = "wiring-mb5",
    feature = "wiring-ac-m15-sc-b01"
))]
pub(crate) mod air_treatment;
#[cfg(feature = "hal")]
pub mod buzzer;
#[cfg(any(test, feature = "hal"))]
pub(crate) mod contacts;
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub(crate) mod deadline;
#[cfg(feature = "hal")]
pub(crate) mod fan;
#[cfg(feature = "hal")]
pub(crate) mod io;
#[cfg(feature = "hal")]
pub mod lights;
#[cfg(feature = "hal")]
mod pwm;
#[cfg(feature = "hal")]
pub mod watchdog;
