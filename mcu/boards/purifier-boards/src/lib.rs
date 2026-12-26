//! One pin map per board in board/, one peripheral setup in init.rs.
//! - board/{mb3,meb1,mb5,vb4,za1}.rs: pins, timers, buses and active levels.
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
#[cfg(feature = "hal")]
mod init;
#[cfg(feature = "hal")]
mod resources;
#[cfg(not(feature = "ports"))]
mod settings;
#[cfg(test)]
mod tests;

pub use boot::*;
pub use clocks::timing;
#[cfg(feature = "ports")]
pub use drivers::fan::emergency_stop;
pub use drivers::sup_tick;
#[cfg(feature = "hal")]
pub use drivers::{
    Oled, TransferError, critical, deadline::start_motor_executor, debug_halt,
    sup_tick::SUPERVISOR_PERIOD_MS, watchdog,
};
#[cfg(feature = "mb3")]
pub use drivers::{
    buzzer,
    contacts::{DoorInput, TouchInput, take_pulses},
    deadline::{on_deadline_interrupt, wait_for_tick},
    i2c as bus, lights as aqi_led,
};
#[cfg(feature = "hal")]
pub use init::init;
#[cfg(feature = "hal")]
pub use resources::*;
#[cfg(not(feature = "ports"))]
pub use {drivers::fan as fan_clock, purifier_profiles::whole_hz::*, settings::*};

#[cfg(any(
    all(
        feature = "mb3",
        any(feature = "meb1", feature = "mb5", feature = "vb4", feature = "za1")
    ),
    all(
        feature = "meb1",
        any(feature = "mb5", feature = "vb4", feature = "za1")
    ),
    all(feature = "mb5", any(feature = "vb4", feature = "za1")),
    all(feature = "vb4", feature = "za1"),
))]
compile_error!("select one board per ELF");
