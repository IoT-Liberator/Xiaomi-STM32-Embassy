//! The field catalogue: where each understood value lives, and which regions are mapped but not understood.

use core::marker::PhantomData;
use core::ops::Range;

use crate::value::{
    AppExtra, AqiSamples, AqiSum, AqiThreshold, BeepState, ChildLock, Country, FilterMaxTime,
    FilterUse, I2cRecoveries, LedLevel, LedState, Marker, Mode, Opaque16, PurifyVolume, RawWord,
    RunState, Speed, StoredVersion, UseTime, Value,
};
use crate::{SIZE, Slot, location};

/// How well a field's meaning is established from v17.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Confidence {
    /// Address and role follow directly from the setter → queue → slot-table path.
    High,
    /// Address is proven; the name, unit or meaning of values rests on context.
    Medium,
    /// Mapped by v17 but not understood.
    Unknown,
}

/// Untyped description of a field, for tables and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldInfo {
    /// Short name.
    pub name: &'static str,
    /// First byte.
    pub address: u16,
    /// Length in bytes.
    pub len: u16,
    /// v17 slot id, if the field is written through the slot table.
    pub slot: Option<Slot>,
    /// Confidence in the interpretation.
    pub confidence: Confidence,
    /// Whether [`crate::Record`] owns these bytes. Alias fields overlap an owned field and are not owned.
    pub record_owned: bool,
}

impl FieldInfo {
    /// Byte range of the field.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.address as usize..self.address as usize + self.len as usize
    }
}

/// A typed field: an address plus the value type stored there.
pub struct Field<V> {
    info: FieldInfo,
    value: PhantomData<fn() -> V>,
}

impl<V> Clone for Field<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V> Copy for Field<V> {}

impl<V: Value> Field<V> {
    /// A slot-mapped field. Fails at compile time if the slot is outside the table or the field leaves the device.
    const fn slot(
        name: &'static str,
        slot: u8,
        confidence: Confidence,
        record_owned: bool,
    ) -> Self {
        let Some(at) = location(Slot(slot)) else {
            panic!("slot outside the v17 table")
        };
        Self::at(
            name,
            at.address(),
            Some(Slot(slot)),
            confidence,
            record_owned,
        )
    }

    const fn at(
        name: &'static str,
        address: u16,
        slot: Option<Slot>,
        confidence: Confidence,
        record_owned: bool,
    ) -> Self {
        assert!(
            address as usize + V::LEN <= SIZE,
            "field outside the device"
        );
        #[allow(clippy::cast_possible_truncation, reason = "value widths are 4 or 16")]
        let len = V::LEN as u16;
        Self {
            info: FieldInfo {
                name,
                address,
                len,
                slot,
                confidence,
                record_owned,
            },
            value: PhantomData,
        }
    }

    /// Untyped description.
    #[must_use]
    pub const fn info(&self) -> FieldInfo {
        self.info
    }

    /// Byte range of the field.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.info.range()
    }
}

use Confidence::{High, Medium};

/// Model marker, 16 bytes at `0x0020`, not slot-mapped (v17 init `0x08016E8C` compares 15 bytes).
pub const MARKER: Field<Marker> = Field::at("marker", 0x0020, None, High, true);
/// Saved mode.
pub const MODE: Field<Mode> = Field::slot("mode", 0x00, Medium, true);
/// Use-time counter.
pub const USE_TIME: Field<UseTime> = Field::slot("use_time", 0x0C, Medium, true);
/// App-extra word.
pub const APP_EXTRA: Field<AppExtra> = Field::slot("app_extra", 0x0D, Medium, true);
/// Brightness level.
pub const LED_LEVEL: Field<LedLevel> = Field::slot("led_level", 0x1C, High, true);
/// I2C recovery counter.
pub const I2C_RECOVERIES: Field<I2cRecoveries> = Field::slot("i2c_recoveries", 0x74, High, true);
/// Saved run state.
pub const RUN_STATE: Field<RunState> = Field::slot("run_state", 0x3F, High, true);
/// Stored firmware version.
pub const STORED_VERSION: Field<StoredVersion> = Field::slot("stored_version", 0x41, High, true);
/// Child lock.
pub const CHILD_LOCK: Field<ChildLock> = Field::slot("child_lock", 0x43, High, true);
/// Country code.
pub const COUNTRY: Field<Country> = Field::slot("country", 0x53, Medium, true);
/// AQI threshold.
pub const AQI_THRESHOLD_GOOD_H: Field<AqiThreshold> =
    Field::slot("aqi_threshold_good_h", 0x71, High, true);
/// Saved LED state.
pub const LED_STATE: Field<LedState> = Field::slot("led_state", 0x73, Medium, true);
/// Speed set-points of the six levels (slots `0x45..=0x4A`).
pub const LEVEL_SPEED: [Field<Speed>; 6] = [
    Field::slot("level_speed[0]", 0x45, High, true),
    Field::slot("level_speed[1]", 0x46, High, true),
    Field::slot("level_speed[2]", 0x47, High, true),
    Field::slot("level_speed[3]", 0x48, High, true),
    Field::slot("level_speed[4]", 0x49, High, true),
    Field::slot("level_speed[5]", 0x4A, High, true),
];
/// Favourite-mode speed set-point.
pub const FAVORITE_SPEED: Field<Speed> = Field::slot("favorite_speed", 0x4B, High, true);
/// Weighted filter-use aggregate.
pub const FILTER_USE: Field<FilterUse> = Field::slot("filter_use", 0x59, High, true);
/// Purified-volume counter.
pub const PURIFY_VOLUME: Field<PurifyVolume> = Field::slot("purify_volume", 0x5A, Medium, true);
/// Average-AQI running sum.
pub const AQI_SUM: Field<AqiSum> = Field::slot("aqi_sum", 0x5B, High, true);
/// Average-AQI sample count.
pub const AQI_SAMPLES: Field<AqiSamples> = Field::slot("aqi_samples", 0x5C, High, true);
/// Configured filter life.
pub const FILTER_MAX_TIME: Field<FilterMaxTime> = Field::slot("filter_max_time", 0x69, High, true);
/// `Cola0` string half (v17 `0x08019354`), 16 bytes at `0x02A0`. Owns the bytes that [`DATA_RESET`] and
/// [`SUBMODE`] alias.
pub const COLA0: Field<Opaque16> = Field::slot("cola0", 0x54, Medium, true);
/// `Cola1` string half (v17 `0x080193D8`), 16 bytes at `0x02C0`.
pub const COLA1: Field<Opaque16> = Field::slot("cola1", 0x55, Medium, true);
/// Beep state at the parked location `0x1FE0`. Every parked slot aliases these four bytes.
pub const BEEP_STATE: Field<BeepState> = Field::slot("beep_state", 0x1D, High, true);

/// Alias: "data reset" word, slot `0x75`, the first four bytes of [`COLA0`]. v17's table really maps both
/// here; whether both are written on a real device is an open question. Not part of [`crate::Record`].
pub const DATA_RESET: Field<RawWord> =
    Field::slot("data_reset (alias in cola0)", 0x75, Medium, false);
/// Alias: sub-mode word, slot `0x76`, bytes 4..8 of [`COLA0`]. Not part of [`crate::Record`].
pub const SUBMODE: Field<RawWord> = Field::slot("submode (alias in cola0)", 0x76, Medium, false);

/// Every field of this catalogue.
pub const ALL: &[FieldInfo] = &[
    MARKER.info(),
    MODE.info(),
    USE_TIME.info(),
    APP_EXTRA.info(),
    LED_LEVEL.info(),
    I2C_RECOVERIES.info(),
    RUN_STATE.info(),
    STORED_VERSION.info(),
    CHILD_LOCK.info(),
    COUNTRY.info(),
    AQI_THRESHOLD_GOOD_H.info(),
    LED_STATE.info(),
    LEVEL_SPEED[0].info(),
    LEVEL_SPEED[1].info(),
    LEVEL_SPEED[2].info(),
    LEVEL_SPEED[3].info(),
    LEVEL_SPEED[4].info(),
    LEVEL_SPEED[5].info(),
    FAVORITE_SPEED.info(),
    FILTER_USE.info(),
    PURIFY_VOLUME.info(),
    AQI_SUM.info(),
    AQI_SAMPLES.info(),
    FILTER_MAX_TIME.info(),
    COLA0.info(),
    COLA1.info(),
    BEEP_STATE.info(),
    DATA_RESET.info(),
    SUBMODE.info(),
];

/// A region v17 maps through its slot table but whose content we do not interpret. Preserved byte for byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Region {
    /// First byte.
    pub start: u16,
    /// Length in bytes.
    pub len: u16,
    /// First slot id mapped into the region.
    pub first_slot: Slot,
    /// Last slot id mapped into the region.
    pub last_slot: Slot,
    /// What is known.
    pub note: &'static str,
}

impl Region {
    /// Byte range of the region.
    #[must_use]
    pub const fn range(&self) -> Range<usize> {
        self.start as usize..self.start as usize + self.len as usize
    }
}

const fn region(start: u16, len: u16, first: u8, last: u8, note: &'static str) -> Region {
    assert!(start as usize + len as usize <= SIZE);
    Region {
        start,
        len,
        first_slot: Slot(first),
        last_slot: Slot(last),
        note,
    }
}

/// Mapped-but-unknown regions. Single-slot entries are assumed to be 4 bytes long because every
/// slot whose width is proven is a 4-byte word (the two 16-byte strings aside).
pub const UNKNOWN_REGIONS: &[Region] = &[
    region(0x0044, 4, 0x01, 0x01, "unknown word"),
    region(0x0054, 4, 0x1E, 0x1E, "unknown word"),
    region(
        0x0060,
        0x180,
        0x21,
        0x2C,
        "twelve 32-byte pages, one slot each; structure unknown",
    ),
    region(0x01EC, 4, 0x44, 0x44, "unknown word"),
    region(
        0x0220,
        28,
        0x4C,
        0x52,
        "seven unknown words after the speed table",
    ),
    region(0x0240, 4, 0x57, 0x57, "unknown word"),
    region(
        0x0260,
        24,
        0x5D,
        0x62,
        "six words range-checked at boot by v17 init; look like two time-of-day pairs plus flags, unconfirmed",
    ),
    region(0x0280, 24, 0x63, 0x68, "six unknown words"),
    region(
        0x02E0,
        32,
        0x77,
        0x77,
        "last table entry; width unknown, whole page reserved",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slot_mapped_fields_sit_where_the_slot_table_says() {
        for info in ALL {
            if let Some(slot) = info.slot {
                assert_eq!(
                    location(slot).map(crate::Location::address),
                    Some(info.address),
                    "{}",
                    info.name
                );
            }
        }
    }

    #[test]
    fn record_owned_fields_and_unknown_regions_are_pairwise_disjoint() {
        let owned = ALL
            .iter()
            .filter(|f| f.record_owned)
            .map(|f| (f.name, f.range()));
        let unknown = UNKNOWN_REGIONS.iter().map(|r| (r.note, r.range()));
        let all: std::vec::Vec<_> = owned.chain(unknown).collect();
        for (i, (name_a, a)) in all.iter().enumerate() {
            for (name_b, b) in &all[i + 1..] {
                assert!(
                    a.end <= b.start || b.end <= a.start,
                    "{name_a} overlaps {name_b}"
                );
            }
        }
    }

    #[test]
    fn alias_fields_lie_inside_an_owned_field() {
        for alias in ALL.iter().filter(|f| !f.record_owned) {
            let inside = |f: &&FieldInfo| {
                f.record_owned
                    && f.range().start <= alias.range().start
                    && alias.range().end <= f.range().end
            };
            assert!(ALL.iter().any(|f| inside(&f)), "{}", alias.name);
        }
    }

    #[test]
    fn unknown_regions_cover_exactly_their_slots() {
        for r in UNKNOWN_REGIONS {
            let first = location(r.first_slot).unwrap().address();
            let last = location(r.last_slot).unwrap().address();
            assert_eq!(first, r.start, "{}", r.note);
            assert!(usize::from(last) < r.range().end, "{}", r.note);
        }
    }

    extern crate std;
}
