//! Blocking master for the I2C controller of STM32F1, STM32F4 and GD32F30x.
//!
//! Two things matter here beside the transfer itself:
//!
//! - **The end of a read** does not depend on how fast the software is. An acknowledge
//!   withdrawn too late lets the device send one byte more, and it can then hold SDA low.
//!   So the last bytes are taken while the controller stretches the clock.
//! - **A blocked bus** is freed. The device gets clocks by hand until it lets SDA go, then a
//!   STOP, and the controller is reset and set up again.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use embedded_hal::i2c::{ErrorKind, NoAcknowledgeSource};

mod master;
mod wires;

pub use master::Master;

/// Registers of the controller, by their offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reg {
    /// Control 1.
    Cr1 = 0x00,
    /// Control 2, the input clock in its low bits.
    Cr2 = 0x04,
    /// Data.
    Dr = 0x10,
    /// Status 1. Error flags are cleared by writing 0.
    Sr1 = 0x14,
    /// Status 2. Reading it after status 1 clears `ADDR`.
    Sr2 = 0x18,
    /// Clock control.
    Ccr = 0x1C,
    /// Rise time.
    Trise = 0x20,
}

/// One controller with its two pins.
pub trait Port {
    /// Read a register.
    fn read(&mut self, reg: Reg) -> u16;
    /// Write a register.
    fn write(&mut self, reg: Reg, value: u16);
    /// Time that never stops, in microseconds.
    fn now_us(&mut self) -> u64;
    /// Run a few register accesses without an interrupt in between.
    fn at_once<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R;
    /// Give the pins to [`Port::scl`] and [`Port::sda`], both high, or back to the
    /// controller.
    fn by_hand(&mut self, on: bool);
    /// Pull SCL low or let it go.
    fn scl(&mut self, high: bool);
    /// Pull SDA low or let it go.
    fn sda(&mut self, high: bool);
    /// The level of SDA.
    fn sda_high(&mut self) -> bool;
}

/// Why a transfer failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No device has the address, or it did not take a byte.
    Nack(NoAcknowledgeSource),
    /// The bus was not free, also after a recovery.
    Blocked,
    /// The controller did not go on in time. It has been through a recovery.
    Timeout,
    /// SDA was not as sent.
    Arbitration,
}

impl embedded_hal::i2c::Error for Error {
    fn kind(&self) -> ErrorKind {
        match self {
            Self::Nack(source) => ErrorKind::NoAcknowledge(*source),
            Self::Blocked => ErrorKind::Bus,
            Self::Timeout => ErrorKind::Other,
            Self::Arbitration => ErrorKind::ArbitrationLoss,
        }
    }
}
