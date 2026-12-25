//! Reader of the filter's RFID tag: a CLRC663-family front end at I2C address 0x28.
//!
//! Only what the filter tag needs: ISO/IEC 14443 A at 106 kbit/s, REQA, the anticollision and
//! select cascade, and the NTAG commands READ, WRITE and PWD_AUTH. CRCs are computed here, not
//! by the chip. The reader answers only while its reset line is low; the caller drives it.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use embedded_hal_async::i2c::I2c;

mod chip;
pub mod ntag;
mod selection;
pub mod xiaomi;

pub use chip::{ADDRESS, Clrc663, cmd, reg};
pub use selection::{Tag, bcc_ok, crc_a, select, select_frame};

/// Reader or tag failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// I2C failure (no reader, or the reader held in reset).
    Bus(E),
    /// No answer in time (no tag in the field).
    Timeout,
    /// The reader flagged an error; the value of its error register.
    Rx(u8),
    /// The tag answered something this driver does not accept: wrong length, BCC, or a NAK.
    Frame,
}

/// Operations used by the tag protocol, independent of the front-end register layout.
/// Access is local to the bus owner. Its futures need not implement Send.
#[allow(async_fn_in_trait)]
pub trait Reader<B: I2c> {
    /// Enable the field and prepare for ISO 14443A selection.
    async fn begin(&mut self, bus: &mut B) -> Result<(), Error<B::Error>>;
    /// Return the reader to the idle state, including after a failed scan.
    async fn idle(&mut self, bus: &mut B) -> Result<(), Error<B::Error>>;
    /// Receive the reply to a frame with last_bits valid bits in its final byte (0 means 8).
    async fn exchange(
        &mut self,
        bus: &mut B,
        tx: &[u8],
        last_bits: u8,
        rx: &mut [u8],
    ) -> Result<usize, Error<B::Error>>;
    /// Retrieve the four-bit reply to a write, including controller-specific short-frame handling.
    async fn write_reply(&mut self, bus: &mut B, tx: &[u8]) -> Result<u8, Error<B::Error>>;
}
