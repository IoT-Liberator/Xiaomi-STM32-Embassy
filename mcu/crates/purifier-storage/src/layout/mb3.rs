//! The settings EEPROM of the Air Purifier 3H, as its original firmware 0017 (v17) lays it out:
//! how to recognise it and where the words are that this firmware uses. The whole layout,
//! and how sure each field is, is in `docs/apps/purifier/eeprom-layout.md`.
#![warn(clippy::pedantic)]

use super::{Entry, MARKER_OFFSET, Slots};
use core::ops::Range;

/// Device capacity in bytes.
pub const SIZE: usize = 8192;
/// 7-bit I2C address of the device.
pub const I2C_ADDRESS: u8 = 0x50;
/// The two 16-byte `Cola` strings. They may identify the device: never log them.
pub const COLA: [Range<usize>; 2] = [0x02A0..0x02B0, 0x02C0..0x02D0];

/// The model text with its terminating NUL. v17 initialises the EEPROM again when the text
/// is not there.
const MARKER: [u8; 16] = *b"smartmi_air_ma4\0";

/// Whether a prefix contains the full 3H marker. Other products use this
/// to reject a foreign layout before writing their own settings.
#[must_use]
pub fn has_marker(bytes: &[u8]) -> bool {
    bytes
        .get(MARKER_OFFSET..)
        .is_some_and(|rest| rest.starts_with(&MARKER))
}

/// Whether this is a whole image with the model marker.
#[must_use]
pub fn recognises(bytes: &[u8]) -> bool {
    bytes.len() == SIZE && has_marker(bytes)
}

pub(super) const SLOTS: Slots = Slots {
    power: Cell::RUN_STATE.index(),
    mode: Cell::MODE.index(),
    favorite: Cell::FAVORITE_SPEED.index(),
    brightness: Cell::LED_LEVEL.index(),
    buzzer: Cell::BEEP.index(),
    lock: Some(Cell::CHILD_LOCK.index()),
};

pub(super) fn field(slot: usize) -> Option<Entry> {
    // The device needs only offsets. Keep the descriptive labels in host
    // tools without maintaining a second address map.
    const ADDRESSES: [u16; CELL_COUNT] = {
        let mut offsets = [0; CELL_COUNT];
        let mut i = 0;
        while i < CELL_COUNT {
            offsets[i] = CELLS[i].1;
            i += 1;
        }
        offsets
    };
    Some((*ADDRESSES.get(slot)?, 4, slot != Cell::HW_VERSION.index()))
}

/// One EEPROM word this firmware keeps. All but the filter ID are fields of v17.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell(usize);
impl Cell {
    /// Weighted seconds of use of the current filter.
    pub const FILTER_USE: Self = Self(0);
    /// Running seconds accumulated across all filters.
    pub const USE_TIME: Self = Self(1);
    /// Control mode.
    pub const MODE: Self = Self(2);
    /// Brightness level.
    pub const LED_LEVEL: Self = Self(3);
    /// Power state.
    pub const RUN_STATE: Self = Self(4);
    /// Child lock state.
    pub const CHILD_LOCK: Self = Self(5);
    /// Audible feedback setting.
    pub const BEEP: Self = Self(6);
    /// Country setting.
    pub const COUNTRY: Self = Self(7);
    /// Good air threshold.
    pub const AQI_GOOD: Self = Self(8);
    /// Favorite speed in RPM.
    pub const FAVORITE_SPEED: Self = Self(15);
    /// Rated filter lifetime in hours.
    pub const FILTER_MAX: Self = Self(16);
    /// Application settings word.
    pub const APP_EXTRA: Self = Self(17);
    /// Accumulated volume of purified air.
    pub const PURIFY_VOLUME: Self = Self(18);
    /// Sum of sampled air quality values.
    pub const AQI_SUM: Self = Self(19);
    /// Sample count for the mean air quality.
    pub const AQI_SAMPLES: Self = Self(20);
    /// Temperature unit of the display.
    pub const TEMP_UNIT: Self = Self(21);
    /// Hardware version, read only.
    pub const HW_VERSION: Self = Self(22);
    /// I²C recovery count.
    pub const I2C_ERRORS: Self = Self(23);
    /// Word `i` (0–7) of the two cola fields (MIIO 15:4).
    #[must_use]
    pub const fn cola(i: usize) -> Self {
        Self(24 + if i < 8 { i } else { 7 })
    }
    /// ID of the filter whose use `FILTER_USE` holds, outside v17's table (see [`filter_id`]).
    pub const FILTER_ID_LO: Self = Self(32);
    /// Last three filter ID bytes and the validity tag.
    pub const FILTER_ID_HI: Self = Self(33);
    /// The `i`-th level speed.
    #[must_use]
    pub const fn level_speed(i: usize) -> Self {
        Self(9 + if i < 6 { i } else { 5 })
    }
}
const CELL_COUNT: usize = 34;
/// Our own words, in a page that v17 never maps or reads: its fields end at `0x02E3`, but for
/// one at `0x1FE0`.
const FILTER_ID_ADDRESS: u16 = 0x0400;
/// Top byte of [`Cell::FILTER_ID_HI`] when the words hold a filter ID.
const FILTER_ID_TAG: u8 = 0x5A;
const FILTER_ID_UPDATING: u8 = 0;
pub(crate) const FILTER_ID_RECORD: [usize; 2] =
    [Cell::FILTER_ID_LO.index(), Cell::FILTER_ID_HI.index()];

/// Whether the saved filter use can be associated with an RFID tag.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterId {
    /// The stock image has never stored a filter ID. The original filter use still applies.
    Unset,
    /// The filter ID and use may be from different updates. Reconcile from a readable tag.
    Interrupted,
    /// A complete association.
    Known([u8; 7]),
}
/// Name and address of each cell, in [`Cell`] order.
const CELLS: [(&str, u16); CELL_COUNT] = [
    ("filter_use", 0x0244),
    ("use_time", 0x0048),
    ("mode", 0x0040),
    ("led_level", 0x0050),
    ("run_state", 0x01E0),
    ("child_lock", 0x01E8),
    ("beep", 0x1FE0),
    ("country", 0x01F0),
    ("aqi_good", 0x01F4),
    ("level_speed[0]", 0x0200),
    ("level_speed[1]", 0x0204),
    ("level_speed[2]", 0x0208),
    ("level_speed[3]", 0x020C),
    ("level_speed[4]", 0x0210),
    ("level_speed[5]", 0x0214),
    ("favorite_speed", 0x0218),
    ("filter_max_time", 0x0298),
    ("app_extra", 0x004C),
    ("purify_volume", 0x0248),
    ("aqi_sum", 0x024C),
    ("aqi_samples", 0x0250),
    ("temp_unit", 0x02E0),
    ("hw_version", 0x0240),
    ("i2c_errors", 0x0058),
    ("cola0[0]", 0x02A0),
    ("cola0[1]", 0x02A4),
    ("cola0[2]", 0x02A8),
    ("cola0[3]", 0x02AC),
    ("cola1[0]", 0x02C0),
    ("cola1[1]", 0x02C4),
    ("cola1[2]", 0x02C8),
    ("cola1[3]", 0x02CC),
    ("filter_id_lo", FILTER_ID_ADDRESS),
    ("filter_id_hi", FILTER_ID_ADDRESS + 4),
];

impl Cell {
    /// Number of words in the 3H synchronisation table.
    pub const COUNT: usize = CELL_COUNT;

    /// Position in the synchronisation table.
    #[must_use]
    pub const fn index(self) -> usize {
        self.0
    }

    /// Label, byte offset and write permission for a table entry.
    #[must_use]
    pub fn mapping(index: usize) -> Option<(&'static str, u16, bool)> {
        let &(name, address) = CELLS.get(index)?;
        Some((name, address, index != Self::HW_VERSION.0))
    }
}

/// Encode the private filter ID extension. Stock v17 does not keep a filter ID.
#[must_use]
pub fn filter_id_words(filter_id: [u8; 7]) -> [u32; 2] {
    [
        u32::from_le_bytes([filter_id[0], filter_id[1], filter_id[2], filter_id[3]]),
        u32::from_le_bytes([filter_id[4], filter_id[5], filter_id[6], FILTER_ID_TAG]),
    ]
}

/// Read the private extension when it has a valid tag.
#[must_use]
pub fn filter_id(words: [u32; 2]) -> Option<[u8; 7]> {
    match filter_id_state(words) {
        FilterId::Known(filter_id) => Some(filter_id),
        FilterId::Unset | FilterId::Interrupted => None,
    }
}

/// Decode the existing filter ID and validity bytes, including incomplete writes.
#[must_use]
pub fn filter_id_state(words: [u32; 2]) -> FilterId {
    let lo = words[0].to_le_bytes();
    let hi = words[1].to_le_bytes();
    let filter_id = [lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2]];
    if hi[3] == FILTER_ID_TAG && filter_id != [0xff; 7] {
        FilterId::Known(filter_id)
    } else if words == [u32::MAX; 2] {
        FilterId::Unset
    } else {
        FilterId::Interrupted
    }
}

pub(crate) fn unconfirmed_filter_id(mut words: [u32; 2]) -> [u32; 2] {
    let mut hi = words[1].to_le_bytes();
    hi[3] = FILTER_ID_UPDATING;
    words[1] = u32::from_le_bytes(hi);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_needs_its_length_the_text_and_the_terminator() {
        let mut image = [0xFF; SIZE];
        assert!(!recognises(&image));
        image[0x20..0x30].copy_from_slice(b"smartmi_air_ma4\0");
        assert!(recognises(&image));
        assert!(has_marker(&image[..0x30]));
        assert!(!has_marker(&image[..0x2F]));
        assert!(!has_marker(&[]));
        assert!(!recognises(&image[..0x30]));
        assert!(!recognises(&image[..SIZE - 1]));
        assert!(!recognises(&[]));
        image[0x2F] = b'x';
        assert!(!recognises(&image));
        image[0x2F] = 0;
        image[0x2E] = b'5';
        assert!(!recognises(&image));
    }
    #[test]
    fn word_map_has_distinct_aligned_slots_and_preserves_extension() {
        for (i, &(_, start)) in CELLS.iter().enumerate() {
            assert_eq!(start % 4, 0);
            assert!(usize::from(start) + 4 <= SIZE);
            assert!(CELLS[..i].iter().all(|&(_, addr)| addr != start));
            assert_eq!(Cell::mapping(i).unwrap().2, i != Cell::HW_VERSION.index());
        }
        assert_eq!(CELLS[Cell::FILTER_ID_LO.index()].1, 0x0400);
        assert_eq!(CELLS[Cell::FILTER_ID_HI.index()].1, 0x0404);
        assert_eq!(filter_id([u32::MAX; 2]), None);
        let expected_filter_id = [4, 5, 6, 7, 8, 9, 10];
        assert_eq!(
            filter_id_words(expected_filter_id),
            [0x0706_0504, 0x5a0a_0908]
        );
        assert_eq!(
            filter_id(filter_id_words(expected_filter_id)),
            Some(expected_filter_id)
        );
    }
}
