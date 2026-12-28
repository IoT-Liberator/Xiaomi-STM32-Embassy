//! Frames of the particle sensors, found in a byte stream.
//! [`Parser::push_measurement`] checks framing, checksum and sensor status.
//! [`LengthCheck`] controls the high length byte. A framing or checksum
//! failure advances the search by one byte. A complete frame with a
//! rejected status is consumed without renewing the measurement.
//! [`Reading::compatibility_pm10`] supplies the numeric field for Matter.
//! [`Reading::physical_pm10`] requires a known mass layout. H44's separate
//! Auto index is decoded by `crates/purifier-sensors/src/pm.rs`.
//! [`stock_h42`] is the conversion for header-0x42 sensors on every board.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

pub mod cubic;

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

/// One validated frame: the sensor kind and its 13 data words, as sent (big-endian on the wire).
///
/// Word layout (Plantower PMS5003 manual V2.3, Appendix I; see `PMS5003_UART.md`): 0–2 PM1.0, PM2.5
/// and PM10 at CF=1, 3–5 the same in the atmospheric environment, 6–11 particle counts per 0.1 L
/// above 0.3, 0.5, 1.0, 2.5, 5.0 and 10 µm, 12 reserved (high byte: version, low byte: error code on
/// the sensors seen so far). Availability depends on the frame kind. H44 keeps the legacy
/// service 91 mapping for the PM1.0 and PM10 words, whose mass interpretation is provisional.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    kind: Kind,
    words: [u16; WORDS],
}

impl Reading {
    /// A reading with only the PM2.5 (CF=1) word set; for tests, tools and simulation.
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
    /// Raw PM2.5 at CF=1 (word 1, bytes 6–7), µg/m³; every kind sends it. Use
    /// [`Reading::reported_pm25`] for what the 3H reports.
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
    /// Physical PM10 at CF=1, µg/m³, from a frame with a known layout.
    /// A generic H44 header does not establish the concentration layout.
    #[must_use]
    pub fn physical_pm10(&self) -> Option<u16> {
        matches!(self.kind, Kind::H42).then(|| self.word(2))
    }
    /// Speed of the sensor's own fan, in the sensor's unit (about 620 while running). Only the
    /// header-0x42 sensor sends it, in word 3 where the manual puts atmospheric PM1.0: it rises
    /// after power-up and falls to 0 while the fan is held still.
    #[must_use]
    pub fn fan_speed(&self) -> Option<u16> {
        matches!(self.kind, Kind::H42).then(|| self.word(3))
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

    /// PM2.5 of the 3H in µg/m³. An H42 reading is converted by [`stock_h42`], except that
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

/// Highest PM2.5 value reported for a header-0x42 sensor: the most the display and MIIO show.
pub const REPORTED_MAX: u16 = 999;

/// The conversion of the originals for header-0x42 sensors, before display limits
/// (as in the 3H's firmware 17):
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

/// Validate exactly one frame. The 3H accepts any high length byte when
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
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LengthCheck {
    /// The 3H and segment receivers accept any checksum-covered high byte.
    LowByte,
    /// The buffered receivers require the full length 0x001c.
    BothBytes,
}

/// Streaming parser with resynchronisation; holds at most one frame.
pub struct Parser {
    buf: [u8; FRAME_LEN],
    len: usize,
}
impl Parser {
    /// Create an empty parser.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buf: [0; FRAME_LEN],
            len: 0,
        }
    }
    /// Push one byte; returns a reading when it completes a valid frame.
    pub fn push(&mut self, byte: u8) -> Option<Reading> {
        self.push_frame(byte, LengthCheck::LowByte)
    }

    fn push_frame(&mut self, byte: u8, length: LengthCheck) -> Option<Reading> {
        if let Some(slot) = self.buf.get_mut(self.len) {
            *slot = byte;
            self.len = self.len.saturating_add(1);
        }
        if self.len < FRAME_LEN {
            return None;
        }
        // Reject an impossible length before consuming the frame. The next
        // header may already be in the buffer, even if the checksum matches.
        if (length == LengthCheck::LowByte || self.buf.get(2) == Some(&0))
            && let Some(r) = decode(&self.buf)
        {
            self.len = 0;
            Some(r)
        } else {
            self.buf.copy_within(1.., 0);
            self.len = FRAME_LEN.saturating_sub(1);
            None
        }
    }
    /// Deliver only usable measurements. Preserve raw frames through
    /// `push` for diagnostics. A nonzero status is unqualified on H42/H43,
    /// whereas H44 uses this byte to select a secondary channel layout.
    pub fn push_measurement(&mut self, byte: u8, length: LengthCheck) -> Option<Reading> {
        let reading = self.push_frame(byte, length)?;
        (reading.kind() == Kind::H44 || reading.error() == 0).then_some(reading)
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
