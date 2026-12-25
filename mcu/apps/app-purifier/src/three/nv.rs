//! The words of the 3H's memory that this firmware uses, as the original keeps them. Each
//! has a stored and a wanted value. One is written at a time and read back.
use eeprom_3h::Cell;

/// The memory is read twice before anything is believed: from its start up to here, and
/// one chunk at the end for the buzzer.
pub const PREFIX: usize = 0x410;
/// See [`PREFIX`].
pub const TAIL: u16 = 0x1FE0;
/// Bytes of one read.
pub const CHUNK: usize = 16;
/// All bytes of one pass.
pub const LEN: usize = PREFIX + CHUNK;
const MARKER: core::ops::Range<usize> = 0x20..0x30;

/// Address of a chunk of the image, None past its end.
#[must_use]
pub fn chunk(at: usize) -> Option<u16> {
    if at < PREFIX {
        u16::try_from(at).ok()
    } else {
        (at == PREFIX).then_some(TAIL)
    }
}

/// Where a word of the memory lies in the image.
fn place(address: u16) -> Option<core::ops::Range<usize>> {
    let start = match address.checked_sub(TAIL) {
        Some(rest) => PREFIX + usize::from(rest),
        None => usize::from(address),
    };
    let end = start.checked_add(4)?;
    (end <= LEN).then_some(start..end)
}

/// Stored and wanted words. Without the original's name in the memory there are none, and
/// nothing is written.
pub struct Words {
    known: bool,
    stored: [u32; Cell::COUNT],
    wanted: [u32; Cell::COUNT],
}

impl Default for Words {
    fn default() -> Self {
        Self::new()
    }
}

impl Words {
    /// Nothing read yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            known: false,
            stored: [0; Cell::COUNT],
            wanted: [0; Cell::COUNT],
        }
    }

    /// Take a verified image. False: it is not a 3H's.
    pub fn take(&mut self, image: &[u8; LEN]) -> bool {
        self.known = image.get(MARKER) == Some(b"smartmi_air_ma4\0");
        for (index, word) in self.stored.iter_mut().enumerate() {
            *word = Cell::mapping(index)
                .and_then(|(_, address, _)| image.get(place(address)?)?.first_chunk())
                .map_or(0, |bytes| u32::from_le_bytes(*bytes));
        }
        self.wanted = self.stored;
        self.known
    }

    /// The value a word has or will have.
    #[must_use]
    pub fn value(&self, cell: Cell) -> Option<u32> {
        self.known
            .then(|| self.wanted.get(cell.index()).copied())
            .flatten()
    }

    /// Ask for a value. A read-only word keeps its own.
    pub fn want(&mut self, cell: Cell, value: u32) {
        let index = cell.index();
        if Cell::mapping(index).is_some_and(|(_, _, writable)| writable)
            && let Some(word) = self.wanted.get_mut(index)
        {
            *word = value;
        }
    }

    /// Add to a counter. A word that was never written holds only ones, which is -1: it
    /// counts on from there, where saturating would keep it there for good.
    pub fn add(&mut self, cell: Cell, amount: u32) {
        if let Some(now) = self.value(cell) {
            let sum = if now == u32::MAX {
                now.wrapping_add(amount)
            } else {
                now.saturating_add(amount)
            };
            self.want(cell, sum);
        }
    }

    /// The next word to write: its number, address and value.
    #[must_use]
    pub fn due(&self) -> Option<(usize, u16, u32)> {
        if !self.known {
            return None;
        }
        let index = self
            .stored
            .iter()
            .zip(&self.wanted)
            .position(|(stored, wanted)| stored != wanted)?;
        let (_, address, _) = Cell::mapping(index)?;
        Some((index, address, *self.wanted.get(index)?))
    }

    /// What a word was read back as. Another value than wanted is written again.
    pub fn confirm(&mut self, index: usize, value: u32) {
        if let Some(word) = self.stored.get_mut(index) {
            *word = value;
        }
    }
}
