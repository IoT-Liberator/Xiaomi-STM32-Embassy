//! [`Driver`] owns the particle stream, Cubic identity and control state.
//! Feed one byte at a time through [`Driver::push`], call [`Driver::poll`]
//! for nonblocking UART and line requests and report each TX completion.
//! [`Parser`] in parser.rs validates 32-byte frames and resynchronizes the stream.
//! Only accepted samples advance the clock in purifier-runtime/src/fresh_readings.rs.
//! [`Reading::capabilities`] identifies physical channels. [`CoarseIndex`]
//! carries the control index separately from [`Reading::compatibility_pm10`]
//! for service 91. [`stock_h42`] is the shared reporting conversion.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod channels;
mod control;
pub mod cubic;
mod driver;
mod parser;

pub use channels::{Capabilities, CoarseIndex};
pub use control::{Line, State, WRITE_MS};
pub use driver::{Driver, Sample};
pub use parser::{Parser, Stats, decode, encode};

/// Frame length in bytes.
pub const FRAME_LEN: usize = 32;
/// Sensor kind, from the first header byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Header 0x42.
    H42,
    /// Header 0x43.
    H43,
    /// Header 0x44.
    H44,
}
impl Kind {
    /// Header byte.
    #[must_use]
    pub const fn header(self) -> u8 {
        match self {
            Self::H42 => 0x42,
            Self::H43 => 0x43,
            Self::H44 => 0x44,
        }
    }
    /// Interpret a header byte.
    #[must_use]
    pub const fn from_header(b: u8) -> Option<Self> {
        match b {
            0x42 => Some(Self::H42),
            0x43 => Some(Self::H43),
            0x44 => Some(Self::H44),
            _ => None,
        }
    }
}
/// Number of 16-bit data words between the length field and the checksum.
pub const WORDS: usize = 13;

/// A validated frame with all 13 big-endian words in wire order.
/// Words 0–2 are the conventional CF=1 fields. The interpretation of the
/// remaining words varies by sensor. See [`Reading::capabilities`] before
/// using them. The service 91 compatibility fields remain available on
/// H44 even though their mass interpretation is provisional.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    kind: Kind,
    words: [u16; WORDS],
}

impl Reading {
    /// A fixture with only the PM2.5 (CF=1) word set.
    #[must_use]
    pub const fn new(kind: Kind, pm25: u16) -> Self {
        Self {
            kind,
            words: [0, pm25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }
    /// A reading with every data word given.
    #[must_use]
    pub const fn from_words(kind: Kind, words: [u16; WORDS]) -> Self {
        Self { kind, words }
    }
    /// Sensor kind.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        self.kind
    }
    /// All 13 data words as received.
    #[must_use]
    pub const fn words(&self) -> &[u16; WORDS] {
        &self.words
    }
    fn word(&self, i: usize) -> u16 {
        self.words.get(i).copied().unwrap_or(0)
    }
    /// Whether this kind supplies the PM1.0 and PM10 compatibility fields.
    const fn has_compatibility_fields(&self) -> bool {
        matches!(self.kind, Kind::H42 | Kind::H44)
    }
    /// Raw PM2.5 at CF=1 (word 1, bytes 6–7), µg/m³. Use
    /// [`Reading::reported_pm25`] for the capped H42 reporting conversion.
    #[must_use]
    pub fn pm25(&self) -> u16 {
        self.word(1)
    }
    /// Word 0 for service 91:10. H42 supplies CF=1 PM1.0 in µg/m³.
    /// H44 supplies the same word for compatibility. H43 returns `None`.
    #[must_use]
    pub fn compatibility_pm1(&self) -> Option<u16> {
        self.has_compatibility_fields().then(|| self.word(0))
    }
    /// Word 2 for service 91:11. H42 supplies CF=1 PM10 in µg/m³.
    /// H44 supplies the same word for compatibility. H43 returns `None`.
    /// Use [`Reading::physical_pm10`] when a qualified mass reading is required.
    #[must_use]
    pub fn compatibility_pm10(&self) -> Option<u16> {
        self.has_compatibility_fields().then(|| self.word(2))
    }
    /// High byte of the reserved word (byte 28): a version on the sensors seen so far (`0x9A` on
    /// the header-0x42 sensor, `0x80` on the header-0x43 one).
    #[must_use]
    pub fn version(&self) -> u8 {
        self.word(12).to_be_bytes()[0]
    }
    /// Low byte of the reserved word (byte 29): an error code on later Plantower sensors.
    #[must_use]
    pub fn error(&self) -> u8 {
        self.word(12).to_be_bytes()[1]
    }

    /// PM2.5 in µg/m³ for the capped reporting contract. An H42 reading is converted by [`stock_h42`], except that
    /// 0 and 1 stay as they are and nothing is above [`REPORTED_MAX`]. H43 and H44 return
    /// the raw concentration.
    #[must_use]
    pub fn reported_pm25(&self) -> u16 {
        match self.kind {
            Kind::H42 if self.pm25() >= 2 => stock_h42(self.pm25()).min(REPORTED_MAX),
            _ => self.pm25(),
        }
    }
}

/// Upper bound used by the capped H42 reporting contract.
pub const REPORTED_MAX: u16 = 999;

/// The original H42 conversion before display limits is
/// `0.38 × raw / (0.62 - 0.0003 × raw)`, and 999 from 1000 on.
///
/// The three exact results reflect floating-point truncation in the original
/// double-precision calculation. All other inputs in 2..=999 match the rational curve.
/// Just below 1000 it exceeds 999.
#[must_use]
pub fn stock_h42(raw: u16) -> u16 {
    match raw {
        0 | 1 => 0,
        1000.. => 999,
        40 => 24,
        496 => 399,
        800 => 799,
        _ => {
            let x = u32::from(raw);
            // 2 <= x <= 999: the divisor is at least 3203.
            let y = 3800u32
                .saturating_mul(x)
                .checked_div(6200u32.saturating_sub(x.saturating_mul(3)))
                .unwrap_or(0);
            u16::try_from(y).unwrap_or(u16::MAX)
        }
    }
}
