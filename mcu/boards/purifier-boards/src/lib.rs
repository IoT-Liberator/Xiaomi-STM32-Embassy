//! Hardware for the five purifier models. Start with the file named after
//! the board in `board/`: mb3 (3H), meb1 (Elite), mb5 (4), vb4 (4 Pro) or za1 (Smartmi).
//!
//! - `board/mb3.rs` gives each 3H task its own peripherals. Its dedicated
//!   drivers, boot record and slot handoff live in `board/mb3/`.
//! - `ports/init.rs` turns the other four pin maps into one `Ports` instance.
//!   The drivers that share that ownership model live in `ports/`.
//! - `shared/` contains the I2C, OLED, interrupt and timer code used by both.
//!
//! The application imports its selected board through this crate root.
#![no_std]
#![deny(unsafe_code)]

mod board;
mod shared;
pub use board::timing;
pub use shared::sup_tick;
#[cfg(feature = "hal")]
pub use shared::{Oled, TransferError, critical, debug_halt, sup_tick::SUPERVISOR_PERIOD_MS};

#[cfg(not(feature = "ports"))]
pub use board::mb3::*;
#[cfg(feature = "mb3")]
pub use shared::i2c as bus;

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

#[cfg(feature = "ports")]
#[allow(unsafe_code)]
mod ports;
#[cfg(all(feature = "ports", not(feature = "meb1")))]
pub use ports::loader;
#[cfg(feature = "meb1")]
pub use ports::receive;
#[cfg(feature = "ports")]
pub use ports::start;
#[cfg(feature = "ports")]
pub use ports::{
    Bus, Motor, Ports, emergency_stop, init, program, start_motor_executor, take_reset_cause,
    unique_id,
};
