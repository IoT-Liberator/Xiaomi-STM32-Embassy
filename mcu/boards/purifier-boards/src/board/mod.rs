//! One pin map per Cargo selector. The selected map is `wiring` in init.rs.
//! To add a model, start at Model in mcu/crates/slot-image/src/product.rs.
//! pinout.rs derives register handles and interrupt masks from the HAL tokens.
#[cfg(feature = "ports")]
use embassy_stm32::gpio::Level;
#[cfg(feature = "ports")]
pub(crate) mod idle;
#[cfg(feature = "hal")]
mod pinout;

#[cfg(feature = "mb3")]
pub(crate) mod mb3;
#[cfg(feature = "mb3")]
pub(crate) use mb3 as wiring;
#[cfg(feature = "meb1")]
pub(crate) mod meb1;
#[cfg(feature = "meb1")]
pub(crate) use meb1 as wiring;
#[cfg(feature = "mb5")]
pub(crate) mod mb5;
#[cfg(feature = "mb5")]
pub(crate) use mb5 as wiring;
#[cfg(feature = "vb4")]
pub(crate) mod vb4;
#[cfg(feature = "vb4")]
pub(crate) use vb4 as wiring;
#[cfg(feature = "za1")]
pub(crate) mod za1;
#[cfg(feature = "za1")]
pub(crate) use za1 as wiring;
