//! Per-model pin assignments, motor timing, boot and recovery.
#![no_std]
#![deny(unsafe_code)]
/// Air-quality LED PWM outputs.
#[cfg(feature = "mb3")]
#[allow(unsafe_code)]
pub mod aqi_led;
/// Reset-persistent boot attempt record.
#[allow(unsafe_code)]
#[cfg(not(feature = "ports"))]
pub mod boot_attempt;
/// The two I2C buses.
#[cfg(feature = "mb3")]
pub mod bus;
/// Buzzer PWM output.
#[cfg(feature = "mb3")]
#[allow(unsafe_code)]
pub mod buzzer;
#[cfg(feature = "mb3")]
mod contacts;
#[cfg(feature = "mb3")]
pub use contacts::{DoorInput, TouchInput, take_pulses};
/// Clock tree.
#[cfg(not(feature = "ports"))]
pub mod clocks;
/// Critical-section implementation and interrupt priority levels.
#[cfg(feature = "hal")]
#[allow(unsafe_code)]
pub mod critical;
/// Timers that stop while a debugger halts the core.
#[cfg(feature = "hal")]
pub mod debug_halt;
/// Fan timer divider calculation.
#[cfg(not(feature = "ports"))]
pub mod fan_clock;
/// Startup cleanup and register constants.
#[allow(unsafe_code)]
#[cfg(not(feature = "ports"))]
pub mod handoff;
#[cfg(feature = "hal")]
mod oled;
#[cfg(feature = "hal")]
pub use oled::{Oled, TransferError};
/// Dedicated motor-supervisor timer.
pub mod sup_tick;
/// Stock update handover.
#[allow(unsafe_code)]
#[cfg(not(feature = "ports"))]
pub mod update_entry;
/// The independent watchdog.
#[cfg(feature = "mb3")]
pub mod watchdog;
/// Supervisor timer period in milliseconds.
#[cfg(feature = "hal")]
pub use sup_tick::SUPERVISOR_PERIOD_MS;

#[cfg(not(feature = "ports"))]
mod mb3;
#[cfg(not(feature = "ports"))]
pub use mb3::*;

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

/// Effective clock rates and peripheral dividers.
pub mod timing;

#[cfg(feature = "ports")]
#[allow(unsafe_code)]
mod board;
#[cfg(all(feature = "ports", not(feature = "meb1")))]
pub use board::loader;
#[cfg(feature = "meb1")]
pub use board::receive;
#[cfg(feature = "ports")]
pub use board::start;
#[cfg(feature = "ports")]
pub use board::{
    Bus, Motor, Ports, emergency_stop, init, program, start_motor_executor, take_reset_cause,
    unique_id,
};

#[cfg(any(test, feature = "ports"))]
mod inputs;
