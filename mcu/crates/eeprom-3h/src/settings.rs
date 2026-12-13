/// One EEPROM word this firmware keeps (stock v17 fields, `crate::fields`).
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
    /// Temperature unit (slot `0x77`, `0x02E0`; the crate maps that page as unknown).
    pub const TEMP_UNIT: Self = Self(21);
    /// Hardware version (slot `0x57`), read only.
    pub const HW_VERSION: Self = Self(22);
    /// I²C recovery count.
    pub const I2C_ERRORS: Self = Self(23);
    /// Word `i` (0–7) of the two cola fields (MIIO 15:4).
    #[must_use]
    pub const fn cola(i: usize) -> Self {
        Self(24 + if i < 8 { i } else { 7 })
    }
    /// UID of the filter whose use `FILTER_USE` holds, outside v17's table (see [`filter_uid`]).
    pub const FILTER_UID_LO: Self = Self(32);
    /// Last three UID bytes and the validity tag.
    pub const FILTER_UID_HI: Self = Self(33);
    /// The `i`-th level speed.
    #[must_use]
    pub const fn level_speed(i: usize) -> Self {
        Self(9 + if i < 6 { i } else { 5 })
    }
}
const CELL_COUNT: usize = 34;
/// Our own words, in a page v17 never maps or reads (its table ends at `0x02DF`, plus the
/// reserved page `0x1FE0`; `0x0300..0x1FDF` reads erased on the units).
const FILTER_UID_ADDRESS: u16 = 0x0400;
/// Top byte of [`Cell::FILTER_UID_HI`] when the words hold a UID.
const FILTER_UID_TAG: u8 = 0x5A;
const fn at(field: crate::fields::FieldInfo) -> u16 {
    field.address
}
/// Name and address of each cell, in [`Cell`] order.
const CELLS: [(&str, u16); CELL_COUNT] = {
    use crate::fields as f;
    [
        ("filter_use", at(f::FILTER_USE.info())),
        ("use_time", at(f::USE_TIME.info())),
        ("mode", at(f::MODE.info())),
        ("led_level", at(f::LED_LEVEL.info())),
        ("run_state", at(f::RUN_STATE.info())),
        ("child_lock", at(f::CHILD_LOCK.info())),
        ("beep", at(f::BEEP_STATE.info())),
        ("country", at(f::COUNTRY.info())),
        ("aqi_good", at(f::AQI_THRESHOLD_GOOD_H.info())),
        ("level_speed[0]", at(f::LEVEL_SPEED[0].info())),
        ("level_speed[1]", at(f::LEVEL_SPEED[1].info())),
        ("level_speed[2]", at(f::LEVEL_SPEED[2].info())),
        ("level_speed[3]", at(f::LEVEL_SPEED[3].info())),
        ("level_speed[4]", at(f::LEVEL_SPEED[4].info())),
        ("level_speed[5]", at(f::LEVEL_SPEED[5].info())),
        ("favorite_speed", at(f::FAVORITE_SPEED.info())),
        ("filter_max_time", at(f::FILTER_MAX_TIME.info())),
        ("app_extra", at(f::APP_EXTRA.info())),
        ("purify_volume", at(f::PURIFY_VOLUME.info())),
        ("aqi_sum", at(f::AQI_SUM.info())),
        ("aqi_samples", at(f::AQI_SAMPLES.info())),
        ("temp_unit", slot_address(0x77)),
        ("hw_version", slot_address(0x57)),
        ("i2c_errors", at(f::I2C_RECOVERIES.info())),
        ("cola0[0]", at(f::COLA0.info())),
        ("cola0[1]", at(f::COLA0.info()) + 4),
        ("cola0[2]", at(f::COLA0.info()) + 8),
        ("cola0[3]", at(f::COLA0.info()) + 12),
        ("cola1[0]", at(f::COLA1.info())),
        ("cola1[1]", at(f::COLA1.info()) + 4),
        ("cola1[2]", at(f::COLA1.info()) + 8),
        ("cola1[3]", at(f::COLA1.info()) + 12),
        ("filter_uid_lo", FILTER_UID_ADDRESS),
        ("filter_uid_hi", FILTER_UID_ADDRESS + 4),
    ]
};
const fn slot_address(slot: u8) -> u16 {
    match crate::location(crate::Slot(slot)) {
        Some(at) => at.address(),
        None => panic!("slot outside the v17 table"),
    }
}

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

/// Encode the private UID extension. Stock v17 does not keep a UID.
#[must_use]
pub fn uid_words(uid: [u8; 7]) -> [u32; 2] {
    [
        u32::from_le_bytes([uid[0], uid[1], uid[2], uid[3]]),
        u32::from_le_bytes([uid[4], uid[5], uid[6], FILTER_UID_TAG]),
    ]
}

/// Read the private extension when it has a valid tag.
#[must_use]
pub fn filter_uid(words: [u32; 2]) -> Option<[u8; 7]> {
    let lo = words[0].to_le_bytes();
    let hi = words[1].to_le_bytes();
    (hi[3] == FILTER_UID_TAG).then_some([lo[0], lo[1], lo[2], lo[3], hi[0], hi[1], hi[2]])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn word_map_has_distinct_aligned_slots_and_preserves_extension() {
        for (i, &(_, start)) in CELLS.iter().enumerate() {
            assert_eq!(start % 4, 0);
            assert!(usize::from(start) + 4 <= crate::SIZE);
            assert!(CELLS[..i].iter().all(|&(_, addr)| addr != start));
            assert_eq!(Cell::mapping(i).unwrap().2, i != Cell::HW_VERSION.index());
        }
        assert_eq!(CELLS[Cell::FILTER_UID_LO.index()].1, 0x0400);
        assert_eq!(CELLS[Cell::FILTER_UID_HI.index()].1, 0x0404);
        assert_eq!(filter_uid([u32::MAX; 2]), None);
        let uid = [4, 5, 6, 7, 8, 9, 10];
        assert_eq!(uid_words(uid), [0x0706_0504, 0x5a0a_0908]);
        assert_eq!(filter_uid(uid_words(uid)), Some(uid));
    }
}
