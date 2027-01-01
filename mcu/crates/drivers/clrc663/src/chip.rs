//! The reader chip: its registers, and one frame out and back over the air. The tag commands
//! reach it through [`Reader`].

use crate::{Error, Reader};
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

/// Seven-bit I2C address.
pub const ADDRESS: u8 = 0x28;

/// Registers used here.
pub mod reg {
    /// Command.
    pub const COMMAND: u8 = 0x00;
    /// FIFO control (bit 4 flushes).
    pub const FIFO_CONTROL: u8 = 0x02;
    /// FIFO length, low byte.
    pub const FIFO_LENGTH: u8 = 0x04;
    /// FIFO data.
    pub const FIFO_DATA: u8 = 0x05;
    /// Interrupt flags 0 (bit 4 idle, bit 2 receive, bit 1 error).
    pub const IRQ0: u8 = 0x06;
    /// Interrupt flags 1.
    pub const IRQ1: u8 = 0x07;
    /// Error flags.
    pub const ERROR: u8 = 0x0A;
    /// Driver mode (bit 3 switches the field on).
    pub const DRV_MOD: u8 = 0x28;
    /// Transmit CRC preset (bit 0 enables the CRC).
    pub const TX_CRC_PRESET: u8 = 0x2C;
    /// Receive CRC control (bit 0 enables the CRC).
    pub const RX_CRC_CON: u8 = 0x2D;
    /// Transmit data count (bit 3 sends data, bits 2..0 valid bits of the last byte).
    pub const TX_DATA_NUM: u8 = 0x2E;
    /// Version.
    pub const VERSION: u8 = 0x7F;
}

/// Commands written to [`reg::COMMAND`].
pub mod cmd {
    /// Stop.
    pub const IDLE: u8 = 0x00;
    /// Send the FIFO, then receive.
    pub const TRANSCEIVE: u8 = 0x07;
    /// Load a protocol set from the chip's own table (two FIFO bytes: receive, transmit).
    pub const LOAD_PROTOCOL: u8 = 0x0D;
    /// Soft reset.
    pub const SOFT_RESET: u8 = 0x1F;
}

const IRQ0_IDLE: u8 = 0x10;
const IRQ0_RX: u8 = 0x04;
const IRQ0_ERR: u8 = 0x02;
/// Error register: a frame shorter than the minimum (a 4-bit ACK or NAK).
pub(crate) const MIN_FRAME_ERR: u8 = 0x10;

const DRV_MOD_TX_EN: u8 = 0x08;
const FIFO_FLUSH: u8 = 0x10;
/// Longest wait for an answer, in polling steps of [`POLL_US`].
const ANSWER_POLLS: u32 = 60;
const POLL_US: u32 = 500;

/// The reader, on a bus the caller owns for the duration of each call.
pub struct Clrc663<D> {
    delay: D,
    address: u8,
}

impl<D: DelayNs> Clrc663<D> {
    /// A reader polled with `delay`.
    pub const fn new(delay: D) -> Self {
        Self::with_address(delay, ADDRESS)
    }

    /// A reader at the address declared by its board.
    pub const fn with_address(delay: D, address: u8) -> Self {
        Self { delay, address }
    }

    /// Read a register: its number and the read are two transfers with a stop between, as in
    /// the original 3H firmware.
    ///
    /// # Errors
    /// [`Error::Bus`].
    pub async fn read<B: I2c>(&mut self, bus: &mut B, r: u8) -> Result<u8, Error<B::Error>> {
        let mut b = [0u8];
        bus.write(self.address, &[r]).await.map_err(Error::Bus)?;
        bus.read(self.address, &mut b).await.map_err(Error::Bus)?;
        Ok(b[0])
    }

    /// Write a register.
    ///
    /// # Errors
    /// [`Error::Bus`].
    pub async fn write<B: I2c>(
        &mut self,
        bus: &mut B,
        r: u8,
        value: u8,
    ) -> Result<(), Error<B::Error>> {
        bus.write(self.address, &[r, value])
            .await
            .map_err(Error::Bus)
    }

    async fn modify<B: I2c>(
        &mut self,
        bus: &mut B,
        r: u8,
        set: u8,
        clear: u8,
    ) -> Result<(), Error<B::Error>> {
        let v = self.read(bus, r).await?;
        self.write(bus, r, (v & !clear) | set).await
    }

    async fn flush<B: I2c>(&mut self, bus: &mut B) -> Result<(), Error<B::Error>> {
        self.modify(bus, reg::FIFO_CONTROL, FIFO_FLUSH, 0).await
    }

    /// Soft reset, then ISO/IEC 14443 A at 106 kbit/s from the chip's protocol table, CRCs off
    /// (computed here), field on. Returns the version register.
    ///
    /// # Errors
    /// [`Error::Bus`], or [`Error::Timeout`] when the protocol load does not finish.
    pub async fn start<B: I2c>(&mut self, bus: &mut B) -> Result<u8, Error<B::Error>> {
        let version = self.read(bus, reg::VERSION).await?;
        self.write(bus, reg::COMMAND, cmd::SOFT_RESET).await?;
        self.delay.delay_ms(10).await;
        self.write(bus, reg::COMMAND, cmd::IDLE).await?;
        self.flush(bus).await?;
        self.write(bus, reg::IRQ0, 0x7F).await?;
        self.write(bus, reg::FIFO_DATA, 0x00).await?;
        self.write(bus, reg::FIFO_DATA, 0x00).await?;
        self.write(bus, reg::COMMAND, cmd::LOAD_PROTOCOL).await?;
        let mut done = false;
        for _ in 0..ANSWER_POLLS {
            if self.read(bus, reg::IRQ0).await? & IRQ0_IDLE != 0 {
                done = true;
                break;
            }
            self.delay.delay_us(POLL_US).await;
        }
        if !done {
            return Err(Error::Timeout);
        }
        self.modify(bus, reg::TX_CRC_PRESET, 0, 1).await?;
        self.modify(bus, reg::RX_CRC_CON, 0, 1).await?;
        self.field(bus, true).await?;
        self.delay.delay_ms(5).await;
        Ok(version)
    }

    /// Switch the RF field on or off.
    ///
    /// # Errors
    /// [`Error::Bus`].
    pub async fn field<B: I2c>(&mut self, bus: &mut B, on: bool) -> Result<(), Error<B::Error>> {
        if on {
            self.modify(bus, reg::DRV_MOD, DRV_MOD_TX_EN, 0).await
        } else {
            self.modify(bus, reg::DRV_MOD, 0, DRV_MOD_TX_EN).await
        }
    }

    /// Send `tx` (the last byte with `last_bits` valid bits, 0 for 8) and receive into `rx`.
    /// Returns the number of bytes the reader received (it may exceed `rx.len()`; the rest is
    /// dropped with the FIFO).
    ///
    /// # Errors
    /// [`Error::Bus`], [`Error::Timeout`] or [`Error::Rx`].
    pub async fn transceive<B: I2c>(
        &mut self,
        bus: &mut B,
        tx: &[u8],
        last_bits: u8,
        rx: &mut [u8],
    ) -> Result<usize, Error<B::Error>> {
        self.write(bus, reg::COMMAND, cmd::IDLE).await?;
        self.flush(bus).await?;
        self.write(bus, reg::IRQ0, 0x7F).await?;
        self.write(bus, reg::IRQ1, 0x7F).await?;
        self.write(bus, reg::TX_DATA_NUM, 0x08 | (last_bits & 0x07))
            .await?;
        for &b in tx {
            self.write(bus, reg::FIFO_DATA, b).await?;
        }
        self.write(bus, reg::COMMAND, cmd::TRANSCEIVE).await?;
        let mut irq0 = 0;
        for _ in 0..ANSWER_POLLS {
            irq0 = self.read(bus, reg::IRQ0).await?;
            if irq0 & (IRQ0_RX | IRQ0_ERR) != 0 {
                break;
            }
            self.delay.delay_us(POLL_US).await;
        }
        let error = self.read(bus, reg::ERROR).await?;
        let len = usize::from(self.read(bus, reg::FIFO_LENGTH).await?);
        self.write(bus, reg::COMMAND, cmd::IDLE).await?;
        if irq0 & IRQ0_ERR != 0 {
            return Err(Error::Rx(error));
        }
        if irq0 & IRQ0_RX == 0 {
            return Err(Error::Timeout);
        }
        for slot in rx.iter_mut().take(len) {
            *slot = self.read(bus, reg::FIFO_DATA).await?;
        }
        Ok(len)
    }
}

impl<B: I2c, D: DelayNs> Reader<B> for Clrc663<D> {
    async fn begin(&mut self, bus: &mut B) -> Result<(), Error<B::Error>> {
        self.start(bus).await.map(|_| ())
    }

    async fn idle(&mut self, bus: &mut B) -> Result<(), Error<B::Error>> {
        self.field(bus, false).await
    }

    async fn exchange(
        &mut self,
        bus: &mut B,
        tx: &[u8],
        last_bits: u8,
        rx: &mut [u8],
    ) -> Result<usize, Error<B::Error>> {
        self.transceive(bus, tx, last_bits, rx).await
    }

    async fn write_reply(&mut self, bus: &mut B, tx: &[u8]) -> Result<u8, Error<B::Error>> {
        let mut ans = [0u8; 1];
        match self.transceive(bus, tx, 0, &mut ans).await {
            Ok(1) => Ok(ans[0]),
            // On CLRC663 a four-bit reply raises MinFrameErr but is present in the FIFO.
            Err(Error::Rx(MIN_FRAME_ERR)) => {
                if self.read(bus, reg::FIFO_LENGTH).await? != 1 {
                    return Err(Error::Frame);
                }
                self.read(bus, reg::FIFO_DATA).await
            }
            Ok(_) => Err(Error::Frame),
            Err(e) => Err(e),
        }
    }
}
