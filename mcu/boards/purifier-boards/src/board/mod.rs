//! Each hardware design has one pin map. The 3C (mb4, mb4a) and 4 Lite (rmb1)
//! maps are passive simulation profiles. Products with an installer image
//! select the board feature in apps/purifier/Cargo.toml. See mb5.rs for the 4.
//! A new electrical design starts with Hardware in `mcu/crates/purifier-models/src/lib.rs`.
//! In this directory, a revision file such as `mb5.rs` declares wiring, clocks
//! and startup levels. `pinout.rs` derives register handles, HAL pins and EXTI
//! masks. `profile.rs` describes passive STM32F0 wiring for simulation.
//! In the parent directory, `clocks/mod.rs` applies the clock settings and
//! `init.rs` binds drivers in power and reset order. `resources/mod.rs` assigns
//! peripheral ownership and `resources/motor.rs` applies the final interlock.
#[cfg(feature = "ports")]
use embassy_stm32::gpio::Level;
#[cfg(feature = "polled-io")]
pub(crate) mod idle;
#[cfg(feature = "hal")]
mod pinout;
mod profile;

mod mb4;
mod mb4a;
mod rmb1;

pub use mb4::MB4;
pub use mb4a::MB4A;
pub use profile::{
    BoardProfile, ClimateBus, I2cBus, KeyLayout, PanelBus, Pin, STOCK_APPLICATION_BASE,
    STOCK_SYSTEM_CLOCK_HZ, TimerOutput, UartPins,
};
pub use rmb1::RMB1;

// Every linked installer image selects exactly one HAL pin map.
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
