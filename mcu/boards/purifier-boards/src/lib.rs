//! One pin map per board in board/, one peripheral setup in `init.rs`.
//! - `board/{mb3,meb1,mb5,vb4,za1}.rs`: pins, timers, buses and active levels.
//! - drivers/: fan, contacts, lights, buzzer, watchdog and communication.
//! - clocks/: clock sources and divisors. boot/: reset records and loader protocols.
//! - resources/: handles passed to Embassy tasks or kept by the control loop.
//!
//! The host packer uses the slot layout without pulling in the HAL.
#![no_std]
#![deny(unsafe_code)]

mod board;
mod boot;
pub mod clocks;
mod drivers;
#[cfg(feature = "ports")]
mod init;
#[cfg(feature = "ports")]
mod resources;
#[cfg(not(feature = "polled-io"))]
mod settings;
#[cfg(all(test, not(feature = "polled-io")))]
mod tests;

pub use boot::*;
pub use clocks::timing;
#[cfg(feature = "polled-io")]
pub use drivers::fan::emergency_stop;
pub use drivers::sup_tick;
#[cfg(feature = "ports")]
pub use drivers::{
    Oled, TransferError, critical, deadline::start_motor_executor, debug_halt,
    sup_tick::SUPERVISOR_PERIOD_MS, watchdog,
};
#[cfg(feature = "mb3")]
pub use drivers::{
    buzzer, contacts::TouchInput, deadline::on_deadline_interrupt, i2c as bus, lights as aqi_led,
};
#[cfg(feature = "ports")]
pub use init::init;
#[cfg(feature = "ports")]
pub use resources::*;
#[cfg(not(feature = "polled-io"))]
pub use {drivers::fan as fan_clock, purifier_profiles::whole_hz::*, settings::*};

/// Continuous closed samples needed before allowing a start.
pub const DOOR_CLOSE_STABLE_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(50) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};

/// Maximum gap between door samples during qualification.
pub const DOOR_MAX_SAMPLE_GAP_MS: core::num::NonZeroU32 = match core::num::NonZeroU32::new(20) {
    Some(value) => value,
    None => core::num::NonZeroU32::MIN,
};
