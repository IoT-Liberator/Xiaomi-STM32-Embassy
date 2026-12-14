//! Filter RFID reader on I2C1 at 0x28: a CLRC663-family front end (Version register 0x7F reads
//! 0x18 on the bench unit). v17 register accessors `0x0801B1EC…0x0801B452`; its FIFO accessor
//! uses register 0x05 and its log names IRQ1, both of this family's register map.
//!
//! Only what the filter tag needs: ISO/IEC 14443 A at 106 kbit/s, REQA, the anticollision and
//! select cascade, and the NTAG commands READ and PWD_AUTH. CRCs are computed here, not by the
//! chip. The reader answers only while its reset line (PB8) is low; the caller drives it.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use embedded_hal_async::{delay::DelayNs, i2c::I2c};

pub mod xiaomi;

/// Seven-bit I2C address.
pub const ADDRESS: u8 = 0x28;
/// Version register value of the bench unit's reader.
pub const VERSION_SEEN: u8 = 0x18;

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
const MIN_FRAME_ERR: u8 = 0x10;
const DRV_MOD_TX_EN: u8 = 0x08;
const FIFO_FLUSH: u8 = 0x10;
/// Longest wait for an answer, in polling steps of [`POLL_US`].
const ANSWER_POLLS: u32 = 60;
const POLL_US: u32 = 500;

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

/// Received answer length when the reader returns more than fits.
pub type Len = usize;

/// ISO/IEC 14443-3 CRC_A, low byte first.
#[must_use]
pub fn crc_a(data: &[u8]) -> [u8; 2] {
    let mut crc: u16 = 0x6363;
    for &b in data {
        let low = crc.to_le_bytes()[0];
        let mut ch = b ^ low;
        ch ^= ch << 4;
        crc = (crc >> 8) ^ (u16::from(ch) << 8) ^ (u16::from(ch) << 3) ^ (u16::from(ch) >> 4);
    }
    crc.to_le_bytes()
}

/// The reader, on a bus the caller owns for the duration of each call.
pub struct Clrc663<D> {
    delay: D,
}

impl<D: DelayNs> Clrc663<D> {
    /// A reader polled with `delay`.
    pub const fn new(delay: D) -> Self {
        Self { delay }
    }

    /// Read a register. v17 sends the register number and reads in two transfers, with a stop
    /// between; this does the same.
    ///
    /// # Errors
    /// [`Error::Bus`].
    pub async fn read<B: I2c>(&mut self, bus: &mut B, r: u8) -> Result<u8, Error<B::Error>> {
        let mut b = [0u8];
        bus.write(ADDRESS, &[r]).await.map_err(Error::Bus)?;
        bus.read(ADDRESS, &mut b).await.map_err(Error::Bus)?;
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
        bus.write(ADDRESS, &[r, value]).await.map_err(Error::Bus)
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
    ) -> Result<Len, Error<B::Error>> {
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
    ) -> Result<Len, Error<B::Error>>;
    /// Retrieve the four-bit reply to a write, including controller-specific short-frame handling.
    async fn write_reply(&mut self, bus: &mut B, tx: &[u8]) -> Result<u8, Error<B::Error>>;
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
    ) -> Result<Len, Error<B::Error>> {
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

/// A selected tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    /// Answer to request.
    pub atqa: [u8; 2],
    /// Select acknowledge of the last cascade level.
    pub sak: u8,
    /// UID, `len` bytes valid.
    pub uid: [u8; 10],
    /// UID length: 4, 7 or 10.
    pub len: u8,
}

impl Tag {
    /// The valid UID bytes.
    #[must_use]
    pub fn uid(&self) -> &[u8] {
        self.uid.get(..usize::from(self.len)).unwrap_or(&[])
    }
}

/// Check one anticollision answer (four bytes and their XOR).
#[must_use]
pub fn bcc_ok(part: &[u8; 5]) -> bool {
    part[0] ^ part[1] ^ part[2] ^ part[3] == part[4]
}

/// SELECT frame for a cascade level: `sel 70 uid4 bcc crc`.
#[must_use]
pub fn select_frame(sel: u8, part: &[u8; 5]) -> [u8; 9] {
    let mut frame = [sel, 0x70, part[0], part[1], part[2], part[3], part[4], 0, 0];
    let crc = crc_a(frame.get(..7).unwrap_or(&[]));
    frame[7] = crc[0];
    frame[8] = crc[1];
    frame
}

/// REQA, then the anticollision and select cascade (one tag in the field).
///
/// # Errors
/// [`Error::Timeout`] when no tag answers; [`Error::Frame`] on a bad answer.
pub async fn select<B: I2c, R: Reader<B>>(
    reader: &mut R,
    bus: &mut B,
) -> Result<Tag, Error<B::Error>> {
    let mut atqa = [0u8; 2];
    if reader.exchange(bus, &[0x26], 7, &mut atqa).await? != 2 {
        return Err(Error::Frame);
    }
    let mut tag = Tag {
        atqa,
        sak: 0,
        uid: [0; 10],
        len: 0,
    };
    let mut len = 0usize;
    for sel in [0x93u8, 0x95, 0x97] {
        let mut part = [0u8; 5];
        if reader.exchange(bus, &[sel, 0x20], 0, &mut part).await? != 5 || !bcc_ok(&part) {
            return Err(Error::Frame);
        }
        let mut ans = [0u8; 3];
        if reader
            .exchange(bus, &select_frame(sel, &part), 0, &mut ans)
            .await?
            != 3
            || crc_a(&ans[..1]) != [ans[1], ans[2]]
        {
            return Err(Error::Frame);
        }
        tag.sak = ans[0];
        let cascade = tag.sak & 0x04 != 0;
        let bytes = if cascade { &part[1..4] } else { &part[..4] };
        for &b in bytes {
            let slot = tag.uid.get_mut(len).ok_or(Error::Frame)?;
            *slot = b;
            len = len.checked_add(1).ok_or(Error::Frame)?;
        }
        if !cascade {
            tag.len = u8::try_from(len).map_err(|_| Error::Frame)?;
            return Ok(tag);
        }
    }
    Err(Error::Frame)
}

/// NTAG/Ultralight commands.
pub mod ntag {
    use super::{Error, I2c, MIN_FRAME_ERR, Reader, crc_a};

    /// READ: four pages (16 bytes) from `page`.
    ///
    /// # Errors
    /// [`Error::Frame`] on a NAK (a protected page before authentication) or a bad CRC.
    pub async fn read<B: I2c, R: Reader<B>>(
        reader: &mut R,
        bus: &mut B,
        page: u8,
    ) -> Result<[u8; 16], Error<B::Error>> {
        let crc = crc_a(&[0x30, page]);
        let mut ans = [0u8; 18];
        if reader
            .exchange(bus, &[0x30, page, crc[0], crc[1]], 0, &mut ans)
            .await
            .map_err(nak)?
            != 18
        {
            return Err(Error::Frame);
        }
        let (data, tail) = ans.split_first_chunk::<16>().ok_or(Error::Frame)?;
        if crc_a(data) != tail {
            return Err(Error::Frame);
        }
        Ok(*data)
    }

    /// A 4-bit NAK arrives as MinFrameErr; report it as [`Error::Frame`] like other refusals.
    fn nak<E>(e: Error<E>) -> Error<E> {
        match e {
            Error::Rx(MIN_FRAME_ERR) => Error::Frame,
            other => other,
        }
    }

    /// The 4-bit ACK of WRITE; anything else is a NAK.
    pub const ACK: u8 = 0x0A;

    /// WRITE: one page (4 bytes) at `page`. Pages from 4 on need [`pwd_auth`] first on a
    /// protected tag. The caller should read the page back: the ACK says the tag took it.
    ///
    /// # Errors
    /// [`Error::Frame`] on a NAK or an answer that is not the 4-bit ACK.
    pub async fn write<B: I2c, R: Reader<B>>(
        reader: &mut R,
        bus: &mut B,
        page: u8,
        data: [u8; 4],
    ) -> Result<(), Error<B::Error>> {
        let [d0, d1, d2, d3] = data;
        let crc = crc_a(&[0xA2, page, d0, d1, d2, d3]);
        let nibble = reader
            .write_reply(bus, &[0xA2, page, d0, d1, d2, d3, crc[0], crc[1]])
            .await?;
        if nibble & 0x0F == ACK {
            Ok(())
        } else {
            Err(Error::Frame)
        }
    }

    /// PWD_AUTH with a 32-bit password; returns the tag's PACK.
    ///
    /// # Errors
    /// [`Error::Frame`] on a NAK (wrong password) or a bad CRC.
    pub async fn pwd_auth<B: I2c, R: Reader<B>>(
        reader: &mut R,
        bus: &mut B,
        pwd: [u8; 4],
    ) -> Result<[u8; 2], Error<B::Error>> {
        let mut frame = [0x1B, pwd[0], pwd[1], pwd[2], pwd[3], 0, 0];
        let crc = crc_a(frame.get(..5).unwrap_or(&[]));
        frame[5] = crc[0];
        frame[6] = crc[1];
        let mut ans = [0u8; 4];
        if reader
            .exchange(bus, &frame, 0, &mut ans)
            .await
            .map_err(nak)?
            != 4
            || crc_a(&ans[..2]) != [ans[2], ans[3]]
        {
            return Err(Error::Frame);
        }
        Ok([ans[0], ans[1]])
    }
}
