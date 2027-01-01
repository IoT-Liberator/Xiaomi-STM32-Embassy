//! Measurement framing, checksum and recovery on the particle UART.
//! Driver::push in driver.rs stamps good frames before publishing them.
//! Sensor-channel interpretation belongs to channels.rs.
use super::{FRAME_LEN, Kind, Reading, WORDS};

const LENGTH: [u8; 2] = [0, 0x1c];

/// Validate one complete measurement including both length bytes.
#[must_use]
pub fn decode(frame: &[u8; FRAME_LEN]) -> Option<Reading> {
    let kind = Kind::from_header(*frame.first()?)?;
    if *frame.get(1)? != 0x4d || frame.get(2..4)? != LENGTH {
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
    let header = [reading.kind.header(), 0x4d, LENGTH[0], LENGTH[1]];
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
    /// A recognized two-byte header reserves subsequent bytes for the frame.
    pub(super) const fn in_measurement(&self) -> bool {
        self.len >= 2
    }

    /// Copy the accepted bytes before the next call to push.
    pub(super) const fn accepted_frame(&self) -> [u8; FRAME_LEN] {
        self.buf
    }

    pub(super) const fn stats(&self) -> Stats {
        self.stats
    }

    pub(super) fn note_uart_error(&mut self) {
        self.stats.uart_errors = self.stats.uart_errors.saturating_add(1);
    }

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
    fn candidate(&self) -> Candidate {
        let bytes = self.buf.get(..self.len).unwrap_or_default();
        match bytes {
            [] => Candidate::Pending,
            [head, ..] if Kind::from_header(*head).is_none() => Candidate::Noise,
            [_, marker, ..] if *marker != 0x4d => Candidate::BadHeader,
            [_, _, high, low, ..] if [*high, *low] != LENGTH => Candidate::BadLength,
            _ if self.len < FRAME_LEN => Candidate::Pending,
            _ => decode(&self.buf).map_or(Candidate::BadChecksum, Candidate::Complete),
        }
    }

    /// Push one byte and return the frame before sensor status validation.
    pub fn push(&mut self, byte: u8) -> Option<Reading> {
        *self.buf.get_mut(self.len)? = byte;
        self.len = self.len.saturating_add(1);
        // Keep any viable prefix nested in a rejected candidate.
        loop {
            let rejection = self.candidate();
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
    pub fn push_measurement(&mut self, byte: u8) -> Option<Reading> {
        let reading = self.push(byte)?;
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
