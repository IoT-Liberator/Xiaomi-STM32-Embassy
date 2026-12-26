//! The rule for a line of the MIIO link, written a second time so that tests can compare: printable
//! ASCII ended by CR, one LF after that CR belongs to it, every other byte spoils the line. Both
//! this crate and the link service replay the accepted lines in their integration tests.

use miio_device::{LINE_MAX, REPLY_MS};

/// What the device did after everything it had to send went out.
pub enum Pump {
    Quiet,
    Down,
}

/// Cuts a byte stream into lines, with the time limit the firmware must keep.
///
/// Written from the rule, not from the device: printable bytes accumulate, CR
/// ends the line, one LF after that CR is ignored, and every other byte poisons.
pub struct LineRule {
    buf: Vec<u8>,
    discard: bool,
    /// The previous byte was CR. The next LF belongs to that terminator.
    after_cr: bool,
}

impl LineRule {
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            discard: false,
            after_cr: false,
        }
    }

    /// The time for an answer is over: what there is of a line is lost.
    pub fn timeout(&mut self) {
        if !self.buf.is_empty() {
            self.discard = true;
            self.buf.clear();
        }
    }

    /// `Some` is a complete line that was never poisoned. A poisoned CR yields `None`.
    pub fn feed(&mut self, byte: u8) -> Option<Vec<u8>> {
        if self.after_cr {
            self.after_cr = false;
            if byte == b'\n' {
                return None;
            }
        }
        if byte == b'\r' {
            let line = if self.discard {
                None
            } else {
                Some(std::mem::take(&mut self.buf))
            };
            self.buf.clear();
            self.discard = false;
            self.after_cr = true;
            return line;
        }
        if self.discard || !(32..=126).contains(&byte) || self.buf.len() == LINE_MAX {
            self.discard = true;
            self.buf.clear();
            return None;
        }
        self.buf.push(byte);
        None
    }
}

pub struct ExpectedLines {
    rule: LineRule,
    deadline: Option<u64>,
    /// The lines that must reach the device, without their CR.
    pub lines: Vec<Vec<u8>>,
}

impl ExpectedLines {
    pub fn new() -> Self {
        Self {
            rule: LineRule::new(),
            deadline: Some(2 + REPLY_MS),
            lines: Vec::new(),
        }
    }

    pub fn expire(&mut self, now: u64) {
        let Some(deadline) = self.deadline else {
            return;
        };
        if now < deadline {
            return;
        }
        self.rule.timeout();
        self.deadline = None;
    }

    pub fn note_down(&mut self, pump: &Pump, now: u64) {
        if matches!(pump, Pump::Down) {
            self.deadline = Some(now.saturating_add(REPLY_MS));
        }
    }

    pub fn push(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            let Some(line) = self.rule.feed(byte) else {
                continue;
            };
            if self.deadline.take().is_some() {
                self.lines.push(line);
            }
        }
    }
}

/// Cut `stream` into pieces that arrive `gaps` apart.
pub fn split_stream(stream: &[u8], lengths: &[usize], gaps: &[u64]) -> Vec<(u64, Vec<u8>)> {
    let mut out = Vec::new();
    let mut time = 2u64;
    let mut rest = stream;
    let steps = lengths.len().max(gaps.len());
    if steps == 0 {
        return vec![(time, stream.to_vec())];
    }
    for index in 0..steps {
        let gap = gaps.get(index).copied().unwrap_or(0);
        time = time.saturating_add(gap);
        let take = lengths.get(index).copied().unwrap_or(0).min(rest.len());
        let (head, tail) = rest.split_at(take);
        if !head.is_empty() || gap > 0 {
            out.push((time, head.to_vec()));
        }
        rest = tail;
    }
    if !rest.is_empty() {
        time = time.saturating_add(1);
        out.push((time, rest.to_vec()));
    }
    out
}
