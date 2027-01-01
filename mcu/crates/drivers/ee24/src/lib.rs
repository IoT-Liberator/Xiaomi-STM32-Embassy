//! Serial EEPROM with a two-byte, high-first internal address.
//! The caller supplies the physical attachment and the logical read window.
//! Only the storage owner decides when to program a record.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
pub use bus_config::SerialMemory;

/// Verification granularity. A random read needs two slave addresses,
/// two offset bytes and nine clocks per byte including ACK.
pub const CHUNK: usize = 16;
/// Maximum data bytes buffered for one write, independent of the fitted page.
pub const PAGE: usize = 32;

/// Nominal bus occupancy, excluding start/stop, stretching and write-cycle time.
pub const fn read_time_us(hz: u32) -> u32 {
    const CLOCKS_PER_READ: u32 = (CHUNK as u32 + 4) * 9;
    const MICROS: u32 = CLOCKS_PER_READ * 1_000_000;
    MICROS.div_ceil(hz)
}

/// Tries per chunk before giving up.
pub const ATTEMPTS_PER_CHUNK: u8 = 3;
/// EEPROM configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ee24 {
    address: u8,
    window: usize,
    page_mask: usize,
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
    /// Image length differs from the declared read window.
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
    /// Bind one logical image to a physical device. A known page is a hard
    /// boundary. For uncharacterised parts retain the existing 32-byte
    /// transaction boundary without treating it as measured geometry.
    #[must_use]
    pub const fn new(address: u8, physical: SerialMemory, window: usize) -> Option<Self> {
        if address >= 128
            || physical.address_bytes != 2
            || window == 0
            || window > 65536
            || !window.is_multiple_of(CHUNK)
        {
            return None;
        }
        if let Some(capacity) = physical.capacity
            && (window > capacity || capacity > 65536)
        {
            return None;
        }
        let page = match physical.page_bytes {
            Some(bytes) if !bytes.is_power_of_two() => return None,
            Some(bytes) => bytes,
            None => PAGE,
        };
        if let Some(size) = physical.capacity
            && page > size
        {
            return None;
        }
        Some(Self {
            address,
            window,
            // The page is a power of two. Mask off its column bits.
            page_mask: page.wrapping_neg(),
        })
    }

    /// Check the nominal random-read time against the caller's bus budget.
    #[must_use]
    pub const fn on_bus(
        bus: bus_config::I2cBus,
        address: u8,
        window: usize,
        timeout_us: u32,
    ) -> Option<Self> {
        if read_time_us(bus.hz()) >= timeout_us {
            return None;
        }
        match bus.memory_at(address) {
            Some(geometry) => Self::new(address, geometry, window),
            None => None,
        }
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
            .is_none_or(|end| end > self.window)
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
        if last >= self.window || (start & self.page_mask) != (last & self.page_mask) {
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
    /// Read the declared window twice, retrying failed chunks and checking every byte.
    pub async fn load_verified<B: embedded_hal_async::i2c::I2c>(
        &self,
        bus: &mut B,
        image: &mut [u8],
    ) -> Result<(), LoadError<B::Error>> {
        if image.len() != self.window {
            return Err(LoadError::Length);
        }
        for (i, chunk) in image.chunks_mut(CHUNK).enumerate() {
            self.chunk(bus, i.saturating_mul(CHUNK), chunk).await?;
        }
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
