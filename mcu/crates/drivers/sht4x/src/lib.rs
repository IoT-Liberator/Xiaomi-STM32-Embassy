//! SHT4x single-shot high-precision climate readings.
//! The caller owns the bus. A validated sample retains both unrounded words.
//! Product-specific publication precision is applied in `publication.rs`.
#![no_std]
#![forbid(unsafe_code)]

mod publication;
pub use drv_sensirion::{FRAME_LEN, FrameError, Reading, crc8};
pub use publication::{HUMIDITY_PERCENT, Publication};

/// High precision temperature and relative humidity.
pub const MEASURE: u8 = 0xfd;

/// Time from completing command FD to starting the six-byte read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wait {
    /// Allow ten milliseconds for the conversion.
    Ms10,
    /// Allow twenty milliseconds for the conversion.
    Ms20,
}

/// Meaning of a CRC-valid full-scale word on this attachment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AllOnes {
    /// A valid endpoint.
    Accept,
    /// The pair is unavailable when either word is 0xffff.
    Reject,
}

/// Observed acquisition contract of a single-shot attachment.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Acquisition {
    /// Delay required by this measurement sequence.
    pub wait: Wait,
    /// Whether a full-scale word is a sentinel.
    pub all_ones: AllOnes,
}

/// Lossless sample in sensor units. Only valid frames create one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Measurement {
    temperature: u16,
    humidity: u16,
}

impl Acquisition {
    /// Conversion wait in milliseconds for either bus adapter.
    #[must_use]
    pub const fn delay_ms(self) -> u32 {
        match self.wait {
            Wait::Ms10 => 10,
            Wait::Ms20 => 20,
        }
    }

    /// Check both CRCs and the full-scale contract before exposing either word.
    pub fn decode(self, frame: &[u8; FRAME_LEN]) -> Result<Measurement, FrameError> {
        let &[a, b, c, d, e, f] = frame;
        if crc8([a, b]) != c || crc8([d, e]) != f {
            return Err(FrameError::Crc);
        }
        let temperature = u16::from_be_bytes([a, b]);
        let humidity = u16::from_be_bytes([d, e]);
        if self.all_ones == AllOnes::Reject && (temperature == u16::MAX || humidity == u16::MAX) {
            return Err(FrameError::Invalid);
        }
        Ok(Measurement {
            temperature,
            humidity,
        })
    }
}
