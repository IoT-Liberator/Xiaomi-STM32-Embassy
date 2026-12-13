//! Streaming PM sensor frames. v17 fact: variant selection at 0x0800E06E,
//! frame parser at 0x0801FBFC; kind 42 correction at 0x0801FE28…0x0801FE98,
//! reproduced by [`Reading::reported_pm25`].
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
/// the sensors seen so far). Which words a sensor really fills depends on its kind; the accessors
/// return `None` for a value the kind is not known to provide, so that "absent" never reads as 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    kind: Kind,
    words: [u16; WORDS],
}

/// Particle counts per 0.1 L of air, by lower size bound.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Above 0.3 µm.
    pub um0_3: u16,
    /// Above 0.5 µm.
    pub um0_5: u16,
    /// Above 1.0 µm.
    pub um1_0: u16,
    /// Above 2.5 µm.
    pub um2_5: u16,
    /// Above 5.0 µm.
    pub um5_0: u16,
    /// Above 10 µm.
    pub um10: u16,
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
    /// Whether this kind fills the full Plantower set (PM1, PM10, counts).
    const fn full(&self) -> bool {
        matches!(self.kind, Kind::H42 | Kind::H44)
    }
    /// Raw PM2.5 at CF=1 (word 1, bytes 6–7), µg/m³; every kind sends it and v17 reads it. Use
    /// [`Reading::reported_pm25`] for the value v17 shows.
    #[must_use]
    pub fn pm25(&self) -> u16 {
        self.word(1)
    }
    /// PM1.0 at CF=1, µg/m³. Not sent by header-0x43 sensors.
    #[must_use]
    pub fn pm1(&self) -> Option<u16> {
        self.full().then(|| self.word(0))
    }
    /// PM10 at CF=1, µg/m³. Not sent by header-0x43 sensors.
    #[must_use]
    pub fn pm10(&self) -> Option<u16> {
        self.full().then(|| self.word(2))
    }
    /// PM1.0 in the atmospheric environment, µg/m³. Only header 0x44 is assumed to follow the
    /// manual here: on the header-0x42 sensor in the purifier word 3 holds another value (656 next to
    /// a PM1.0 of 14: the fan speed, see
    /// [`Reading::fan_speed`]), and header-0x43 sensors leave it at 0.
    #[must_use]
    pub fn pm1_atm(&self) -> Option<u16> {
        matches!(self.kind, Kind::H44).then(|| self.word(3))
    }
    /// Speed of the sensor's own fan, in the sensor's unit (about 620 while running). Only the
    /// header-0x42 sensor sends it, in word 3 where the manual puts atmospheric PM1.0: on the bench
    /// it rose 0 → 26 → 398 → 645 after power-up, and fell to 0 while the fan was held still
    /// (2026-12-04).
    #[must_use]
    pub fn fan_speed(&self) -> Option<u16> {
        matches!(self.kind, Kind::H42).then(|| self.word(3))
    }
    /// PM2.5 in the atmospheric environment, µg/m³ (header-0x43 sensors repeat the CF=1 value).
    #[must_use]
    pub fn pm25_atm(&self) -> u16 {
        self.word(4)
    }
    /// PM10 in the atmospheric environment, µg/m³. Not sent by header-0x43 sensors.
    #[must_use]
    pub fn pm10_atm(&self) -> Option<u16> {
        self.full().then(|| self.word(5))
    }
    /// Particle counts. Not sent by header-0x43 sensors.
    #[must_use]
    pub fn counts(&self) -> Option<Counts> {
        self.full().then(|| Counts {
            um0_3: self.word(6),
            um0_5: self.word(7),
            um1_0: self.word(8),
            um2_5: self.word(9),
            um5_0: self.word(10),
            um10: self.word(11),
        })
    }
    /// High byte of the reserved word (byte 28): a version on the sensors seen so far (`0x9A` on
    /// the header-0x42 sensor, `0x80` on the header-0x43 one). v17 does not read it.
    #[must_use]
    pub fn version(&self) -> u8 {
        self.word(12).to_be_bytes()[0]
    }
    /// Low byte of the reserved word (byte 29): an error code on later Plantower sensors. v17
    /// does not read it.
    #[must_use]
    pub fn error(&self) -> u8 {
        self.word(12).to_be_bytes()[1]
    }

    /// PM2.5 with the v17 correction, µg/m³.
    ///
    /// For header-0x42 sensors v17 (`0x0801FE28`…`0x0801FE98`) computes
    /// `(int)(0.38 / (0.62 / raw + 0.0003))` in double precision, which is
    /// `0.38·raw / (0.62 + 0.0003·raw)`: 10 → 6, 75 → 44, 300 → 160, 2300 → 667. The integer form
    /// below gives the same result for every raw value from 2 up (checked on the host against the
    /// IEEE-754 computation). Two deliberate differences, decided by the owner: v17 first clamps
    /// the raw field to 999 (so it never shows more than 412) and maps raw 0 and 1 to 0; here the
    /// whole raw range is corrected, raw 0 and 1 are reported as they are, and the result is
    /// capped at 999 (reached from raw 7750), the most the display and MIIO show. The other kinds
    /// report the raw field.
    #[must_use]
    pub fn reported_pm25(&self) -> u16 {
        match self.kind {
            Kind::H42 => correct_h42(self.pm25()),
            Kind::H43 | Kind::H44 => self.pm25(),
        }
    }
}

/// Highest PM2.5 value reported for a header-0x42 sensor: the most the display and MIIO show.
pub const REPORTED_MAX: u16 = 999;

/// Correction for header-0x42 sensors; see [`Reading::reported_pm25`].
#[must_use]
pub fn correct_h42(raw: u16) -> u16 {
    if raw < 2 {
        return raw;
    }
    let x = u32::from(raw);
    // x <= 65535: 3800·x < 2^28 and the divisor is at least 6206, so nothing overflows.
    let y = 3800u32
        .saturating_mul(x)
        .checked_div(6200u32.saturating_add(3u32.saturating_mul(x)))
        .unwrap_or(0);
    u16::try_from(y).unwrap_or(u16::MAX).min(REPORTED_MAX)
}

/// Validate exactly one frame.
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
    if !cfg!(feature = "mutant-checksum-ignored")
        && sum != u16::from_be_bytes([*frame.get(30)?, *frame.get(31)?])
    {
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
/// Saturating parser counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Valid frames emitted.
    pub frames: u32,
    /// Bytes discarded during resynchronisation.
    pub discarded_bytes: u32,
}
/// Streaming parser with resynchronisation; holds at most one frame.
pub struct Parser {
    buf: [u8; FRAME_LEN],
    len: usize,
    stats: Stats,
}
impl Parser {
    /// Create an empty parser.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buf: [0; FRAME_LEN],
            len: 0,
            stats: Stats {
                frames: 0,
                discarded_bytes: 0,
            },
        }
    }
    /// Push one byte; returns a reading when it completes a valid frame.
    pub fn push(&mut self, byte: u8) -> Option<Reading> {
        if let Some(slot) = self.buf.get_mut(self.len) {
            *slot = byte;
            self.len = self.len.saturating_add(1);
        }
        if self.len < FRAME_LEN {
            return None;
        }
        if let Some(r) = decode(&self.buf) {
            self.len = 0;
            self.stats.frames = self.stats.frames.saturating_add(1);
            Some(r)
        } else {
            self.buf.copy_within(1.., 0);
            self.len = FRAME_LEN.saturating_sub(1);
            self.stats.discarded_bytes = self.stats.discarded_bytes.saturating_add(1);
            None
        }
    }
    /// Return counters.
    #[must_use]
    pub const fn stats(&self) -> Stats {
        self.stats
    }
    /// Drop buffered bytes, keeping counters.
    pub fn reset(&mut self) {
        self.len = 0;
    }
}
impl Default for Parser {
    fn default() -> Self {
        Self::new()
    }
}
