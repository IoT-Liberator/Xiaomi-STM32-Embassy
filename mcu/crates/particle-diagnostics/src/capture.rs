//! An absolute cursor belongs to one transaction. Evict whole records to
//! let a reader that missed a window restart at a known record boundary.
pub(super) const CAPACITY: usize = 4096;
pub(super) const PAYLOAD: usize = 46;

/// The UART can wake on every character. During passive recording, retain
/// contiguous bytes as one timestamped burst, without inspecting the header.
/// Only expose a record after sealing it so a cached fragment stays immutable.
pub(super) struct Burst {
    bytes: [u8; 32],
    used: usize,
    last: u64,
}

impl Burst {
    pub const fn new() -> Self {
        Self {
            bytes: [0; 32],
            used: 0,
            last: 0,
        }
    }
    pub fn due(&self, now: u64) -> bool {
        self.used > 0 && now.saturating_sub(self.last) > 2
    }
    pub fn flush(&mut self, capture: &mut Capture) -> u32 {
        let n = core::mem::take(&mut self.used);
        capture.record(0, self.last, &self.bytes[..n])
    }
    pub fn receive(&mut self, capture: &mut Capture, at: u64, bytes: &[u8]) -> u32 {
        let mut lost = if self.due(at) { self.flush(capture) } else { 0 };
        self.last = at;
        for &byte in bytes {
            self.bytes[self.used] = byte;
            self.used += 1;
            if self.used == self.bytes.len() {
                lost += self.flush(capture);
            }
        }
        lost
    }
}

pub(super) struct Capture {
    bytes: [u8; CAPACITY],
    pub first: u32,
    pub end: u32,
    pub lost: u32,
    pub cursor: u32,
    consumed: u32,
}
impl Capture {
    pub const fn new() -> Self {
        Self {
            bytes: [0; CAPACITY],
            first: 0,
            end: 0,
            lost: 0,
            cursor: 0,
            consumed: 0,
        }
    }
    pub fn clear(&mut self) {
        self.first = 0;
        self.end = 0;
        self.lost = 0;
        self.cursor = 0;
        self.consumed = 0;
    }
    pub fn select(&mut self, offset: u32) -> bool {
        if offset > self.end {
            return false;
        }
        // Selecting the next byte acknowledges the preceding prefix.
        // Repeated GETs never consume data or move the selected fragment.
        self.cursor = offset;
        self.consumed = self.consumed.max(offset);
        true
    }
    fn at(&self, pos: u32) -> u8 {
        self.bytes[pos as usize % CAPACITY]
    }

    pub fn record(&mut self, direction: u8, at: u64, data: &[u8]) -> u32 {
        let before = self.lost;
        for chunk in data.chunks(255) {
            let needed = 6 + chunk.len() as u32;
            while self.end - self.first + needed > CAPACITY as u32 {
                let next = self.first + 6 + u32::from(self.at(self.first + 5));
                self.lost += next.saturating_sub(self.first.max(self.consumed));
                self.first = next;
            }
            let time = (at as u32).to_le_bytes();
            for byte in [direction]
                .into_iter()
                .chain(time)
                .chain([chunk.len() as u8])
                .chain(chunk.iter().copied())
            {
                self.bytes[self.end as usize % CAPACITY] = byte;
                self.end += 1;
            }
        }
        self.lost - before
    }
    pub fn fragment(&self, out: &mut [u8; 60]) -> usize {
        let start = self.cursor.max(self.first);
        let len = (self.end - start).min(PAYLOAD as u32);
        out[4..8].copy_from_slice(&start.to_le_bytes());
        out[8..12].copy_from_slice(&self.end.to_le_bytes());
        out[12] = len as u8;
        out[13] = u8::from(start != self.cursor) | (u8::from(start + len < self.end) << 1);
        for i in 0..len {
            out[14 + i as usize] = self.at(start + i);
        }
        14 + len as usize
    }
}
