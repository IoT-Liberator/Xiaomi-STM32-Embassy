//! Settings EEPROM driver for FT24C64A-class devices: 8192 bytes, two address
//! bytes high first, seven-bit address 0x50 on I2C1.
//! See `docs/rust-rewrite/EEPROM_LAYOUT.md` §1. The only write is one page write
//! ([`Ee24::write_page`]); when a write is allowed is the caller's decision
//! (`app-3h/src/nv.rs`: only into a recognised v17 image).
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
/// Bytes per transfer: 16 data bytes plus three address bytes take about 1.7 ms at 100 kHz, within the board's 5 ms timeout.
pub const CHUNK: usize = 16;
/// Write-page size: one write never crosses a boundary of this many bytes.
pub const PAGE: usize = 32;
/// Tries per chunk before giving up.
pub const ATTEMPTS_PER_CHUNK: u8 = 3;
/// EEPROM configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ee24 {
    address: u8,
    capacity: usize,
}
/// Random read error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error<E> {
    /// I2C failure.
    Bus(E),
    /// Address outside the device.
    Range,
}
/// Verified load error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadError<E> {
    /// Image length differs from capacity.
    Length,
    /// Transfer failed after retries.
    Bus {
        /// Chunk start address.
        offset: usize,
        /// Last bus error.
        error: E,
    },
    /// Verification differs.
    Mismatch {
        /// First differing address.
        offset: usize,
    },
}
impl Ee24 {
    /// Returns none unless capacity is nonzero, at most 65536 and a multiple of CHUNK.
    #[must_use]
    pub const fn new(address: u8, capacity: usize) -> Option<Self> {
        if capacity == 0 || capacity > 65536 || !capacity.is_multiple_of(CHUNK) {
            None
        } else {
            Some(Self { address, capacity })
        }
    }
    /// Device capacity in bytes.
    #[must_use]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }
    /// Read with one random-read transaction; empty buffers require no traffic.
    pub async fn read<B: embedded_hal_async::i2c::I2c>(
        &self,
        bus: &mut B,
        start: usize,
        buf: &mut [u8],
    ) -> Result<(), Error<B::Error>> {
        if start
            .checked_add(buf.len())
            .is_none_or(|end| end > self.capacity)
        {
            return Err(Error::Range);
        }
        if buf.is_empty() {
            return Ok(());
        }
        let addr = u16::try_from(start)
            .map_err(|_| Error::Range)?
            .to_be_bytes();
        bus.write_read(self.address, &addr, buf)
            .await
            .map_err(Error::Bus)
    }
    /// Write `data` at `start` in one transaction (two address bytes, then the data). The
    /// bytes must lie inside one write page. The device then programs for up to 5 ms and
    /// does not answer meanwhile; read the bytes back to know when it is done. An empty
    /// write sends nothing.
    pub async fn write_page<B: embedded_hal_async::i2c::I2c>(
        &self,
        bus: &mut B,
        start: usize,
        data: &[u8],
    ) -> Result<(), Error<B::Error>> {
        if data.is_empty() {
            return Ok(());
        }
        let Some(last) = start.checked_add(data.len()).and_then(|e| e.checked_sub(1)) else {
            return Err(Error::Range);
        };
        if last >= self.capacity || start / PAGE != last / PAGE {
            return Err(Error::Range);
        }
        let mut frame = [0u8; PAGE + 2];
        let addr = u16::try_from(start)
            .map_err(|_| Error::Range)?
            .to_be_bytes();
        let len = data.len().checked_add(2).ok_or(Error::Range)?;
        let out = frame.get_mut(..len).ok_or(Error::Range)?;
        let (head, body) = out.split_at_mut(2);
        head.copy_from_slice(&addr);
        body.copy_from_slice(data);
        bus.write(self.address, out).await.map_err(Error::Bus)
    }
    async fn chunk<B: embedded_hal_async::i2c::I2c>(
        &self,
        bus: &mut B,
        offset: usize,
        buf: &mut [u8],
    ) -> Result<(), LoadError<B::Error>> {
        let mut attempts = 0u8;
        loop {
            match self.read(bus, offset, buf).await {
                Ok(()) => return Ok(()),
                Err(Error::Bus(error)) => {
                    attempts = attempts.saturating_add(1);
                    if attempts >= ATTEMPTS_PER_CHUNK {
                        return Err(LoadError::Bus { offset, error });
                    }
                }
                Err(Error::Range) => return Err(LoadError::Length),
            }
        }
    }
    /// Read the entire device twice, retrying failed chunks and checking every byte.
    pub async fn load_verified<B: embedded_hal_async::i2c::I2c>(
        &self,
        bus: &mut B,
        image: &mut [u8],
    ) -> Result<(), LoadError<B::Error>> {
        if image.len() != self.capacity {
            return Err(LoadError::Length);
        }
        for (i, chunk) in image.chunks_mut(CHUNK).enumerate() {
            self.chunk(bus, i.saturating_mul(CHUNK), chunk).await?;
        }
        if !cfg!(feature = "mutant-no-verify") {
            let mut scratch = [0; CHUNK];
            for (i, chunk) in image.chunks(CHUNK).enumerate() {
                let offset = i.saturating_mul(CHUNK);
                self.chunk(bus, offset, &mut scratch).await?;
                if let Some(pos) = chunk.iter().zip(scratch.iter()).position(|(a, b)| a != b) {
                    return Err(LoadError::Mismatch {
                        offset: offset.saturating_add(pos),
                    });
                }
            }
        }
        Ok(())
    }
}
/// FNV-1a 32-bit digest for comparing images without printing their contents.
#[must_use]
pub const fn digest(data: &[u8]) -> u32 {
    let mut hash = 0x811c9dc5u32;
    let mut remaining = data;
    while let [byte, rest @ ..] = remaining {
        hash = (hash ^ (*byte as u32)).wrapping_mul(0x01000193);
        remaining = rest;
    }
    hash
}
