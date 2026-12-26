//! Select the pin map by the Cargo feature with the same name.
//! 3H also provides the host-side flash layout used by xtask.
//! Each other map calls `pinout!` for its HAL resources. See `idle.rs` for
//! reserved lines, `inputs.rs` for EXTI snapshots and `timing.rs` for clocks.
#[cfg(not(feature = "ports"))]
pub(crate) mod mb3;
#[cfg(feature = "ports")]
use embassy_stm32::gpio::Level;
#[cfg(feature = "ports")]
pub(crate) mod idle;
#[cfg(any(test, feature = "ports"))]
pub(crate) mod inputs;
#[cfg(feature = "ports")]
mod pinout;
pub mod timing;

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
