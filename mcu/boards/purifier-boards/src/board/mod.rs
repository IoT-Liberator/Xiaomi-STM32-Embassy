//! Each hardware design has one pin map. Products sharing the same wiring
//! select the same board feature in apps/purifier/Cargo.toml. See mb5.rs for the 4.
//! To add a model, start at Model in `mcu/crates/purifier-models/src/lib.rs`.
//! `pinout.rs` derives register handles and interrupt masks from the HAL tokens.
//! Each `buzzer` route gives the timer, tone pin and one-based channel.
//! `init.rs` binds the pins to the drivers. See `drivers/i2c.rs` for buses,
//! `drivers/buzzer/mod.rs` for PWM and `drivers/air_treatment.rs`
//! for the outputs gated by motor safety.
#[cfg(feature = "ports")]
use embassy_stm32::gpio::Level;
#[cfg(feature = "polled-io")]
pub(crate) mod idle;
#[cfg(feature = "hal")]
mod pinout;

// Host tests use no pin map. Every linked image selects exactly one.
const SELECTED: usize = cfg!(feature = "mb3") as usize
    + cfg!(feature = "meb1") as usize
    + cfg!(feature = "mb5") as usize
    + cfg!(feature = "vb4") as usize
    + cfg!(feature = "za1") as usize;
const _: () = assert!(matches!(SELECTED, 0 | 1), "select one board per ELF");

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
