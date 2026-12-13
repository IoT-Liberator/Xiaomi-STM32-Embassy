//! Cubic PM2008M request/answer protocol (specification V0.3, `PM2008M_UART.md`).
//!
//! The header-0x43 sensor (PM2008MZ) streams Plantower-style frames after power-up. Its first `0x11`
//! request switches it to request/answer mode for good; a 1 s low pulse on its SET line (PA15)
//! brings the stream back (bench, 2026-12-04). It answers the software version, serial number and
//! calibration coefficient requests, but not the full measurement request.

/// Answer head byte.
pub const HEAD_ANSWER: u8 = 0x16;
/// Request: software version.
pub const REQ_VERSION: [u8; 4] = [0x11, 0x01, 0x1E, 0xD0];
/// Request: serial number.
pub const REQ_SERIAL: [u8; 4] = [0x11, 0x01, 0x1F, 0xCF];
/// Request: particle calibration coefficient.
pub const REQ_CALIBRATION: [u8; 4] = [0x11, 0x01, 0x07, 0xE7];
/// Command code of the version answer.
pub const CMD_VERSION: u8 = 0x1E;
/// Command code of the serial number answer.
pub const CMD_SERIAL: u8 = 0x1F;
/// Command code of the calibration answer.
pub const CMD_CALIBRATION: u8 = 0x07;

/// Longest answer data (the 52-byte measurement); longer frames are rejected.
pub const MAX_DATA: usize = 52;
const MAX_FRAME: usize = MAX_DATA + 4;

/// One validated answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Answer {
    /// Echoed command code.
    pub cmd: u8,
    len: usize,
    data: [u8; MAX_DATA],
}
impl Answer {
    /// The data bytes.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        self.data.get(..self.len).unwrap_or(&[])
    }
}

/// Streaming answer parser with resynchronisation; bytes of other protocols are skipped.
pub struct AnswerParser {
    buf: [u8; MAX_FRAME],
    len: usize,
}
impl AnswerParser {
    /// Empty parser.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            buf: [0; MAX_FRAME],
            len: 0,
        }
    }
    /// Push one byte; returns an answer when it completes a valid one.
    pub fn push(&mut self, byte: u8) -> Option<Answer> {
        if self.len == 0 && byte != HEAD_ANSWER {
            return None;
        }
        if let Some(slot) = self.buf.get_mut(self.len) {
            *slot = byte;
            self.len = self.len.saturating_add(1);
        }
        loop {
            match self.check() {
                Check::More => return None,
                Check::Done(a) => {
                    self.len = 0;
                    return Some(a);
                }
                Check::Bad => self.shift(),
            }
        }
    }
    fn check(&self) -> Check {
        let frame = self.buf.get(..self.len).unwrap_or(&[]);
        let Some(&head) = frame.first() else {
            return Check::More;
        };
        if head != HEAD_ANSWER {
            return Check::Bad;
        }
        let Some(&n) = frame.get(1) else {
            return Check::More;
        };
        let n = usize::from(n);
        // LEN counts CMD and data: at least the CMD byte, at most CMD plus the longest data.
        if n == 0 || n > MAX_DATA.saturating_add(1) {
            return Check::Bad;
        }
        let total = n.saturating_add(3);
        if frame.len() < total {
            return Check::More;
        }
        let frame = frame.get(..total).unwrap_or(&[]);
        if frame.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0 {
            return Check::Bad;
        }
        let mut data = [0; MAX_DATA];
        let body = frame.get(3..total.saturating_sub(1)).unwrap_or(&[]);
        for (d, s) in data.iter_mut().zip(body) {
            *d = *s;
        }
        Check::Done(Answer {
            cmd: frame.get(2).copied().unwrap_or(0),
            len: body.len(),
            data,
        })
    }
    /// Drop the first byte and skip to the next head byte.
    fn shift(&mut self) {
        let rest = self.buf.get(1..self.len).unwrap_or(&[]);
        let skip = rest
            .iter()
            .position(|b| *b == HEAD_ANSWER)
            .map_or(self.len, |p| p.saturating_add(1));
        self.buf.copy_within(skip.min(self.len).., 0);
        self.len = self.len.saturating_sub(skip);
    }
    /// Drop buffered bytes.
    pub fn reset(&mut self) {
        self.len = 0;
    }
}
impl Default for AnswerParser {
    fn default() -> Self {
        Self::new()
    }
}
enum Check {
    More,
    Done(Answer),
    Bad,
}

/// Identity and calibration read from the sensor; each part is `None` when it did not answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// Software version as ASCII, for example `PM V3.01.1.01` (13 bytes on the bench sensor).
    pub version: Option<Text>,
    /// Serial number: five big-endian 16-bit words.
    pub serial: Option<[u16; 5]>,
    /// Calibration coefficient in hundredths (70…150 = 0.70…1.50).
    pub calibration: Option<u8>,
}

/// Up to 16 ASCII bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Text {
    len: usize,
    bytes: [u8; 16],
}
impl Text {
    /// The bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or(&[])
    }
}

impl Identity {
    /// Take one answer into the identity; answers to other commands, or of the wrong length or
    /// range, are ignored.
    pub fn take(&mut self, answer: &Answer) {
        let data = answer.data();
        match answer.cmd {
            CMD_VERSION if !data.is_empty() && data.len() <= 16 && data.is_ascii() => {
                let mut t = Text {
                    len: data.len(),
                    bytes: [0; 16],
                };
                for (d, s) in t.bytes.iter_mut().zip(data) {
                    *d = *s;
                }
                self.version = Some(t);
            }
            CMD_SERIAL if data.len() == 10 => {
                let mut words = [0u16; 5];
                for (w, pair) in words.iter_mut().zip(data.as_chunks::<2>().0) {
                    *w = u16::from_be_bytes(*pair);
                }
                self.serial = Some(words);
            }
            CMD_CALIBRATION => {
                if let [c] = data
                    && (CALIBRATION_MIN..=CALIBRATION_MAX).contains(c)
                {
                    self.calibration = Some(*c);
                }
            }
            _ => {}
        }
    }
}

/// Lowest valid calibration coefficient (0.70).
pub const CALIBRATION_MIN: u8 = 70;
/// Highest valid calibration coefficient (1.50).
pub const CALIBRATION_MAX: u8 = 150;

/// Undo the sensor's own calibration: `value · 100 / coefficient`, truncated (owner decision
/// 2026-12-04; v17 reports the header-0x43 value as sent). A coefficient outside 70…150 leaves
/// the value unchanged.
#[must_use]
pub fn uncalibrate(value: u16, coefficient: u8) -> u16 {
    if !(CALIBRATION_MIN..=CALIBRATION_MAX).contains(&coefficient) {
        return value;
    }
    let y = u32::from(value)
        .saturating_mul(100)
        .checked_div(u32::from(coefficient))
        .unwrap_or(0);
    u16::try_from(y).unwrap_or(u16::MAX)
}
