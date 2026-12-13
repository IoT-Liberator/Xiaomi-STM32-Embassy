//! Logical slot locations in the v17 firmware.
//!
//! v17 never addresses the EEPROM directly: setters queue a slot id, and the writer task looks the id up
//! in a table of `(page, offset)` pairs (RAM `0x20000078`, used at `0x08016752`).

/// Page size as the table's address type.
const PAGE: u16 = 32;
const _: () = assert!(PAGE as usize == crate::PAGE_SIZE);

/// Number of slot ids in the v17 table (`0x00..=0x77`). Inferred from the next object in v17's data
/// section: the firmware does not bounds-check the index.
pub const SLOT_COUNT: usize = 0x78;

/// Address every slot without a place of its own is parked at (table entry page `0xFF`, offset 0).
const PARKED: u16 = 0x1FE0;

/// A v17 logical slot identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Slot(pub u8);

/// A page and byte offset in the EEPROM, as stored in the v17 slot table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Location {
    /// Page number.
    pub page: u8,
    /// Offset within the page.
    pub offset: u8,
}

impl Location {
    /// Absolute byte address: `page * 32 + offset`.
    #[must_use]
    pub const fn address(self) -> u16 {
        self.page as u16 * PAGE + self.offset as u16
    }
}

impl Slot {
    /// Whether this slot maps to the shared "parked" location `0x1FE0`.
    /// Slot `0x1D` (beep state) really lives there; every other parked slot aliases it.
    #[must_use]
    pub const fn is_parked(self) -> bool {
        (self.0 as usize) < SLOT_COUNT && ADDRESSES[self.0 as usize] == PARKED
    }
}

/// Runs of consecutive slots at consecutive addresses: `(first slot, slot count, first address, stride)`.
const RUNS: &[(u8, u8, u16, u16)] = &[
    (0x00, 2, 0x0040, 4),
    (0x0C, 2, 0x0048, 4),
    (0x1C, 1, 0x0050, 4),
    (0x1E, 1, 0x0054, 4),
    (0x21, 12, 0x0060, 32),
    (0x3F, 1, 0x01E0, 4),
    (0x41, 1, 0x01E4, 4),
    (0x43, 2, 0x01E8, 4),
    (0x45, 7, 0x0200, 4),
    (0x4C, 7, 0x0220, 4),
    (0x53, 1, 0x01F0, 4),
    (0x54, 2, 0x02A0, 32),
    (0x57, 1, 0x0240, 4),
    (0x59, 4, 0x0244, 4),
    (0x5D, 6, 0x0260, 4),
    (0x63, 7, 0x0280, 4),
    (0x71, 1, 0x01F4, 4),
    (0x73, 1, 0x01F8, 4),
    (0x74, 1, 0x0058, 4),
    (0x75, 2, 0x02A0, 4),
    (0x77, 1, 0x02E0, 4),
];

const ADDRESSES: [u16; SLOT_COUNT] = {
    let mut table = [PARKED; SLOT_COUNT];
    let mut run = 0;
    while run < RUNS.len() {
        let (first, count, address, stride) = RUNS[run];
        let mut i = 0;
        while i < count {
            table[(first + i) as usize] = address + i as u16 * stride;
            i += 1;
        }
        run += 1;
    }
    table
};

/// Where v17 stores a slot. `None` for ids outside the table (see [`SLOT_COUNT`]).
#[must_use]
pub const fn location(slot: Slot) -> Option<Location> {
    if slot.0 as usize >= SLOT_COUNT {
        return None;
    }
    let address = ADDRESSES[slot.0 as usize];
    #[allow(
        clippy::cast_possible_truncation,
        reason = "address < 8192, so page < 256 and offset < 32"
    )]
    Some(Location {
        page: (address / PAGE) as u8,
        offset: (address % PAGE) as u8,
    })
}
