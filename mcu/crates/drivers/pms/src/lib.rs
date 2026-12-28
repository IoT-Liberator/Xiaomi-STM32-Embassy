//! [`Driver`] owns the particle stream, Cubic identity and control state.
//! Feed one byte at a time through [`Driver::push`], call [`Driver::poll`]
//! for nonblocking UART and line requests and report each TX completion.
//! [`Parser`] validates 32-byte frames and recovers from malformed data.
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

pub use channels::{Capabilities, CoarseIndex};
pub use control::{Line, State};
pub use driver::{Driver, Sample};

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

/// Validate exactly one frame. A permissive receiver accepts any high byte when
/// the checksum covers it. See docs/DRIVER_PMS.md for the profile rules.
#[must_use]
pub fn decode(frame: &[u8; FRAME_LEN]) -> Option<Reading> {
    let kind = Kind::from_header(*frame.first()?)?;
    if *frame.get(1)? != 0x4d || *frame.get(3)? != 0x1c {
        return None;
    }
    let sum = frame
        .iter()
        .take(30)
        .fold(0u16, |a, b| a.wrapping_add(u16::from(*b)));
    if sum != u16::from_be_bytes([*frame.get(30)?, *frame.get(31)?]) {
        return None;
    }
    let mut words = [0u16; WORDS];
    for (i, w) in words.iter_mut().enumerate() {
        let at = i.saturating_mul(2).saturating_add(4);
        *w = u16::from_be_bytes([*frame.get(at)?, *frame.get(at.saturating_add(1))?]);
    }
    Some(Reading { kind, words })
}
/// Build a valid frame for tests, tools and simulation.
#[must_use]
pub fn encode(reading: Reading) -> [u8; FRAME_LEN] {
    let mut f = [0; FRAME_LEN];
    let header = [reading.kind.header(), 0x4d, 0x00, 0x1c];
    for (dst, src) in f.iter_mut().zip(header) {
        *dst = src;
    }
    if let Some(data) = f.get_mut(4..30) {
        for (pair, w) in data.as_chunks_mut::<2>().0.iter_mut().zip(reading.words) {
            *pair = w.to_be_bytes();
        }
    }
    let sum = f
        .iter()
        .take(30)
        .fold(0u16, |a, b| a.wrapping_add(u16::from(*b)));
    if let Some(tail) = f.get_mut(30..) {
        tail.copy_from_slice(&sum.to_be_bytes());
    }
    f
}
/// Which length bytes a receiver checks in addition to the checksum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthCheck {
    /// Accept any checksum-covered high byte.
    LowByte,
    /// Require the full length 0x001c.
    BothBytes,
}

/// Cumulative measurement parser statistics, saturating at u32::MAX.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Complete measurements accepted after status validation.
    pub valid: u32,
    /// Complete candidates with an invalid checksum.
    pub checksum: u32,
    /// Rejected measurement length fields.
    pub length: u32,
    /// Failed header, length or checksum candidates requiring resynchronisation.
    pub resync: u32,
    /// Discontinuities reported by the UART adapter.
    pub uart_errors: u32,
}

enum Candidate {
    Pending,
    Complete(Reading),
    Noise,
    BadHeader,
    BadLength,
    BadChecksum,
}

/// Streaming parser with resynchronisation. Holds at most one frame.
#[derive(Clone, Debug)]
pub struct Parser {
    stats: Stats,
    buf: [u8; FRAME_LEN],
    len: usize,
}
impl Parser {
    /// Create an empty parser.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            stats: Stats {
                valid: 0,
                checksum: 0,
                length: 0,
                resync: 0,
                uart_errors: 0,
            },
            buf: [0; FRAME_LEN],
            len: 0,
        }
    }
    /// Push one byte; returns a reading when it completes a valid frame.
    pub fn push(&mut self, byte: u8) -> Option<Reading> {
        self.push_frame(byte, LengthCheck::LowByte)
    }

    fn candidate(&self, length: LengthCheck) -> Candidate {
        let bytes = self.buf.get(..self.len).unwrap_or_default();
        match bytes {
            [] => Candidate::Pending,
            [head, ..] if Kind::from_header(*head).is_none() => Candidate::Noise,
            [_, marker, ..] if *marker != 0x4d => Candidate::BadHeader,
            [_, _, high, low, ..]
                if *low != 0x1c || (length == LengthCheck::BothBytes && *high != 0) =>
            {
                Candidate::BadLength
            }
            _ if self.len < FRAME_LEN => Candidate::Pending,
            _ => decode(&self.buf).map_or(Candidate::BadChecksum, Candidate::Complete),
        }
    }

    fn push_frame(&mut self, byte: u8, length: LengthCheck) -> Option<Reading> {
        *self.buf.get_mut(self.len)? = byte;
        self.len = self.len.saturating_add(1);
        // Keep any viable prefix nested in a rejected candidate.
        loop {
            let rejection = self.candidate(length);
            match rejection {
                Candidate::Pending => return None,
                Candidate::Complete(reading) => {
                    self.len = 0;
                    return Some(reading);
                }
                Candidate::BadChecksum => {
                    self.stats.checksum = self.stats.checksum.saturating_add(1)
                }
                Candidate::BadLength => self.stats.length = self.stats.length.saturating_add(1),
                Candidate::Noise | Candidate::BadHeader => {}
            }
            if !matches!(rejection, Candidate::Noise) {
                self.stats.resync = self.stats.resync.saturating_add(1);
            }
            self.buf.copy_within(1..self.len, 0);
            self.len = self.len.saturating_sub(1);
        }
    }

    /// Deliver only usable measurements. Preserve raw frames through
    /// `push` for diagnostics. A nonzero status is unqualified on H42/H43,
    /// whereas H44 uses this byte to select a secondary channel layout.
    pub fn push_measurement(&mut self, byte: u8, length: LengthCheck) -> Option<Reading> {
        let reading = self.push_frame(byte, length)?;
        if reading.kind() != Kind::H44 && reading.error() != 0 {
            return None;
        }
        self.stats.valid = self.stats.valid.saturating_add(1);
        Some(reading)
    }

    /// Drop buffered bytes.
    pub fn reset(&mut self) {
        self.len = 0;
    }
}
impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}
