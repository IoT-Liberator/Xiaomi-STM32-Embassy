//! SHT4x single-shot high-precision climate readings.
//! The caller supplies a transaction-scoped bus handle and a conversion delay.
#![no_std]
#![forbid(unsafe_code)]

pub use drv_sensirion::{Error, FRAME_LEN, FrameError, Reading, crc8};
use embedded_hal_async::{delay::DelayNs, i2c::I2c};

/// Seven-bit device address.
pub const ADDRESS: u8 = 0x44;
/// High precision temperature and relative humidity.
pub const MEASURE: u8 = 0xfd;

/// Rounding and timing of the observed controllers. Both outputs use the same units.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conversion {
    /// Elite: scale in thousandths with truncating shifts, then convert to tenths.
    MilliUnits,
    /// 4 and 4 Pro: truncate temperature toward zero and RH to whole percent.
    WholePercent,
}

impl Conversion {
    /// Time between writing FD and reading the six-byte result.
    #[must_use]
    pub const fn delay_ms(self) -> u32 {
        match self {
            Self::MilliUnits => 20,
            Self::WholePercent => 10,
        }
    }

    /// Validate both independent CRCs. Keep signed arithmetic through conversion,
    /// then clamp humidity to the physical range for publication.
    pub fn decode(self, frame: &[u8; FRAME_LEN]) -> Result<Reading, FrameError> {
        let &[a, b, c, d, e, f] = frame;
        if crc8([a, b]) != c || crc8([d, e]) != f {
            return Err(FrameError::Crc);
        }
        let t = i32::from(u16::from_be_bytes([a, b]));
        let h = i32::from(u16::from_be_bytes([d, e]));
        let (temp, rh) = match self {
            Self::MilliUnits => (
                (((t * 21875) >> 13) - 45000) / 100,
                (((h * 15625) >> 13) - 6000) / 100,
            ),
            Self::WholePercent => {
                if t == 65535 || h == 65535 {
                    return Err(FrameError::Invalid);
                }
                ((t * 1750 - 450 * 65535) / 65535, (h * 125 / 65535 - 6) * 10)
            }
        };
        Ok(Reading {
            temp_decic: temp as i16,
            rh_permille: rh.clamp(0, 1000) as u16,
        })
    }

    /// One conversion. Never retain a bus lock across the conversion delay.
    pub async fn measure<B: I2c, D: DelayNs>(
        self,
        bus: &mut B,
        delay: &mut D,
    ) -> Result<Reading, Error<B::Error>> {
        bus.write(ADDRESS, &[MEASURE]).await.map_err(Error::Bus)?;
        delay.delay_ms(self.delay_ms()).await;
        let mut frame = [0; FRAME_LEN];
        bus.read(ADDRESS, &mut frame).await.map_err(Error::Bus)?;
        self.decode(&frame).map_err(Error::Frame)
    }
}
