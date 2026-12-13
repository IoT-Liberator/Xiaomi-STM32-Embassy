//! Shared Sensirion wire CRC, climate units and frame helpers.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

/// Measurement frame length.
pub const FRAME_LEN: usize = 6;
/// Converted sensor reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// Temperature in 0.1 °C.
    pub temp_decic: i16,
    /// Relative humidity in 0.1 %.
    pub rh_permille: u16,
}
/// Invalid measurement frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// CRC mismatch.
    Crc,
    /// Sentinel raw value.
    Invalid,
}
/// Sensor operation failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// I2C failure.
    Bus(E),
    /// Invalid frame.
    Frame(FrameError),
}
/// CRC-8 over two bytes.
#[must_use]
pub const fn crc8(data: [u8; 2]) -> u8 {
    let [a, b] = data;
    let mut crc = 0xff ^ a;
    let mut i = 0u8;
    while i < 16 {
        if i == 8 {
            crc ^= b;
        }
        crc = if crc & 0x80 != 0 {
            (crc << 1) ^ 0x31
        } else {
            crc << 1
        };
        i = i.saturating_add(1u8);
    }
    crc
}
/// Encode raw words with valid CRCs for tests and tools.
#[must_use]
pub const fn encode(raw_t: u16, raw_rh: u16) -> [u8; FRAME_LEN] {
    let [a, b] = raw_t.to_be_bytes();
    let [d, e] = raw_rh.to_be_bytes();
    [a, b, crc8([a, b]), d, e, crc8([d, e])]
}
