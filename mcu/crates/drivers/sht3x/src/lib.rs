//! I2C1 T/RH sensor at 0x44 (PINMAP §4.3). v17 module 0x08020318…0x0802053C;
//! start 0x0802048E / 0x08020534; fetch 0x0802042C…0x08020460;
//! conversion 0x080204E0…0x08020508. CRC validation strengthens v17 behavior.
//! Humidity is reported in tenths of a percent rather than whole percent.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

/// Seven-bit I2C address.
pub const ADDRESS: u8 = 0x44;
/// Start periodic measurements.
pub const CMD_START_PERIODIC: [u8; 2] = [0x21, 0x26];
/// Fetch a measurement.
pub const CMD_FETCH: [u8; 2] = [0xE0, 0x00];
pub use drv_sensirion::{Error, FRAME_LEN, FrameError, Reading, crc8, encode};
/// Consecutive invalid frames after which the start command is sent again.
pub const RESTART_AFTER_INVALID: u8 = 3;
/// Decode and validate a frame.
pub fn decode(frame: &[u8; FRAME_LEN]) -> Result<Reading, FrameError> {
    let &[a, b, c, d, e, f] = frame;
    if !cfg!(feature = "mutant-crc-ignored") && (crc8([a, b]) != c || crc8([d, e]) != f) {
        return Err(FrameError::Crc);
    }
    let t = u16::from_be_bytes([a, b]);
    let rh = u16::from_be_bytes([d, e]);
    if t == u16::MAX || rh == u16::MAX {
        return Err(FrameError::Invalid);
    }
    let temp = u32::from(t).saturating_mul(1750) / 65535;
    let humidity = u32::from(rh).saturating_mul(1000) / 65535;
    Ok(Reading {
        temp_decic: i16::try_from(temp).unwrap_or_default().saturating_sub(450),
        rh_permille: u16::try_from(humidity).unwrap_or_default(),
    })
}
/// State of the periodic sensor.
#[derive(Default)]
pub struct Sht3x {
    started: bool,
    invalid: u8,
}
impl Sht3x {
    /// Create an unstarted sensor.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            started: false,
            invalid: 0,
        }
    }
    /// Whether periodic measurement has been started.
    #[must_use]
    pub const fn is_started(&self) -> bool {
        self.started
    }
    /// Start measurement or fetch and validate one reading. Bus errors require restart.
    pub async fn step<B: embedded_hal_async::i2c::I2c>(
        &mut self,
        bus: &mut B,
    ) -> Result<Option<Reading>, Error<B::Error>> {
        if !self.started {
            bus.write(ADDRESS, &CMD_START_PERIODIC)
                .await
                .map_err(Error::Bus)?;
            self.started = true;
            self.invalid = 0;
            return Ok(None);
        }
        let mut frame = [0; FRAME_LEN];
        if let Err(e) = bus.write(ADDRESS, &CMD_FETCH).await {
            self.started = false;
            self.invalid = 0;
            return Err(Error::Bus(e));
        }
        if let Err(e) = bus.read(ADDRESS, &mut frame).await {
            self.started = false;
            self.invalid = 0;
            return Err(Error::Bus(e));
        }
        match decode(&frame) {
            Ok(reading) => {
                self.invalid = 0;
                Ok(Some(reading))
            }
            Err(e) => {
                self.invalid = self.invalid.saturating_add(1);
                if !cfg!(feature = "mutant-no-restart") && self.invalid >= RESTART_AFTER_INVALID {
                    self.started = false;
                }
                Err(Error::Frame(e))
            }
        }
    }
}
