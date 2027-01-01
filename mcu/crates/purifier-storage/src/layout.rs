//! EEPROM layout declared by the product. Each map under `layout/`
//! defines slot numbers, offsets, widths and write permissions.
//! - 3H in `full_records.rs` uses a full verified image.
//! - Elite in `meb1.rs`, Xiaomi 4 and 4 Pro in `mb5_vb4.rs`, and Smartmi in
//!   `za1.rs` use the occupied prefix and preserve unknown bytes.
//! - `layout/settings.rs` converts those fields to and from controller settings.
//!
//! Elite and Smartmi have no verified on-wire identity marker. Never use
//! these maps to identify a device from EEPROM contents.
pub mod full_records;
mod mb5_vb4;
mod meb1;
mod settings;
mod za1;

use crate::{Codec, Field};
pub use mb5_vb4::{FOUR_ADDRESSES, FOUR_MARKER, decode_four_mode, encode_four_mode};
use purifier_profiles::{Model, SettingsMap, catalogue::Storage};
pub use settings::{Auxiliary, Favorite, Stored};
pub use za1::{GAS_OFFSET, GAS_SLOTS, GESTURE_ENABLE};

/// Start of the 3H and 4 family markers.
pub const MARKER_OFFSET: usize = 0x20;

/// Byte address, width in bytes and write permission.
type Entry = (u16, u8, bool);

/// Logical slots common to the controller across all layouts.
struct Slots {
    power: usize,
    mode: usize,
    favorite: usize,
    brightness: usize,
    buzzer: usize,
    lock: Option<usize>,
}

/// Persistent properties outside the controller settings. A layout can omit
/// a property entirely or store it at a different slot from another board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Property {
    /// Cleaned air in cubic metres.
    CleanedAir,
    /// Sum of PM2.5 mass concentrations. The 3H accumulates AQI separately.
    Pm25Sum,
    /// Number of PM2.5 measurements in the sum.
    Pm25Samples,
    /// Seconds switched on.
    RunningSeconds,
    /// Region code.
    Country,
    /// Display temperature unit in the board's encoding.
    TemperatureUnit,
}

/// Lifetime counters in the original v17 record. AQI is an index, not a PM2.5 mass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageCounter {
    /// Climate I²C outages.
    ClimateBusOutages,
    /// Running seconds accumulated across all filters.
    RunningSeconds,
    /// Accumulated volume of purified air.
    CleanedAir,
    /// Sum of sampled AQI values.
    AqiSum,
    /// Number of AQI samples.
    AqiSamples,
}

/// The full backup carries calibration and the original opaque bytes.
/// A prefix covers only the records used by the selected board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    /// Complete image length in bytes.
    Image(usize),
    /// End of the last mapped field, before rounding to a read boundary.
    Prefix(usize),
}

/// A slot number refers to a field only within its selected EEPROM layout.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    map: SettingsMap,
    field_at: fn(usize) -> Option<Entry>,
}

impl PartialEq for Layout {
    fn eq(&self, other: &Self) -> bool {
        self.map == other.map
    }
}
impl Eq for Layout {}

impl Layout {
    /// Interpret a specific image format.
    #[must_use]
    pub const fn new(map: SettingsMap) -> Self {
        // Select the map once so a fixed firmware image links only the
        // relevant field addresses and write permissions.
        let field_at = match map {
            SettingsMap::FullRecords => full_records::field,
            SettingsMap::CompactRecords => meb1::field,
            SettingsMap::FourRecords => mb5_vb4::field,
            SettingsMap::GasRecords => za1::field,
        };
        Self { map, field_at }
    }

    /// The product's image format, if it declares one.
    #[must_use]
    pub const fn for_model(model: Model) -> Option<Self> {
        match model.product().storage {
            Storage::Records(map) => Some(Self::new(map)),
            Storage::Sparse(_) => None,
        }
    }

    /// Which part of the device needs two verified reads at boot.
    #[must_use]
    #[inline(always)]
    pub const fn coverage(self) -> Coverage {
        match self.map {
            SettingsMap::FullRecords => Coverage::Image(full_records::SIZE),
            SettingsMap::CompactRecords => Coverage::Prefix(meb1::PREFIX_LEN),
            SettingsMap::FourRecords => Coverage::Prefix(mb5_vb4::PREFIX_LEN),
            SettingsMap::GasRecords => Coverage::Prefix(za1::PREFIX_LEN),
        }
    }

    /// Minimum prefix covering the mapped fields. This is not a capacity claim.
    #[must_use]
    pub const fn prefix_len(self) -> usize {
        match self.coverage() {
            Coverage::Image(bytes) | Coverage::Prefix(bytes) => bytes,
        }
    }

    /// Read whole driver chunks, including the last partial mapped chunk.
    #[must_use]
    pub const fn read_len(self) -> usize {
        self.prefix_len().div_ceil(drv_ee24::CHUNK) * drv_ee24::CHUNK
    }

    /// The highest logical slot plus one, including sparse and read-only entries.
    #[must_use]
    pub const fn slot_count(self) -> usize {
        match self.map {
            SettingsMap::FullRecords => full_records::Cell::COUNT,
            SettingsMap::CompactRecords => meb1::SERIAL + 1,
            SettingsMap::FourRecords => FOUR_ADDRESSES.len(),
            SettingsMap::GasRecords => za1::POWER + 1,
        }
    }

    /// Resolve a typed cell only against the v17 map. Its numeric index
    /// can refer to an unrelated field in another layout.
    #[must_use]
    pub const fn record_slot(self, cell: full_records::Cell) -> Option<usize> {
        if matches!(self.map, SettingsMap::FullRecords) {
            Some(cell.index())
        } else {
            None
        }
    }

    /// Physical slots for optional per-unit calibration, in increasing level order.
    #[must_use]
    pub fn level_slot(self, index: usize) -> Option<usize> {
        (index < 6)
            .then(|| full_records::Cell::level_speed(index))
            .and_then(|cell| self.record_slot(cell))
    }

    /// Maximum filter life is a preference independent of the UID mirror.
    #[must_use]
    pub const fn filter_lifetime_slot(self) -> Option<usize> {
        self.record_slot(full_records::Cell::FILTER_MAX)
    }

    /// Resolve an original v17 counter without exposing its physical mapping.
    #[must_use]
    pub const fn usage_counter(self, counter: UsageCounter) -> Option<usize> {
        self.record_slot(match counter {
            UsageCounter::ClimateBusOutages => full_records::Cell::I2C_ERRORS,
            UsageCounter::RunningSeconds => full_records::Cell::USE_TIME,
            UsageCounter::CleanedAir => full_records::Cell::PURIFY_VOLUME,
            UsageCounter::AqiSum => full_records::Cell::AQI_SUM,
            UsageCounter::AqiSamples => full_records::Cell::AQI_SAMPLES,
        })
    }

    /// Only this layout binds a filter ID to a wear counter across two pages.
    #[must_use]
    pub const fn mirrors_filter(self) -> bool {
        matches!(self.map, SettingsMap::FullRecords)
    }

    fn slots(self) -> Slots {
        match self.map {
            SettingsMap::FullRecords => full_records::SLOTS,
            SettingsMap::CompactRecords => meb1::SLOTS,
            SettingsMap::FourRecords => mb5_vb4::SLOTS,
            SettingsMap::GasRecords => za1::SLOTS,
        }
    }

    /// Only a complete, erased slot represents a Favorite that was never set.
    /// A failed read or an unknown value is not evidence of an erased slot.
    #[must_use]
    pub fn favorite_erased(self, image: &[u8]) -> bool {
        self.bytes(image, self.slots().favorite)
            .is_some_and(|bytes| bytes.iter().all(|&b| b == 0xff))
    }

    /// Resolve a property to its logical slot before reading or staging a word.
    #[must_use]
    #[inline(always)]
    pub const fn slot(self, property: Property) -> Option<usize> {
        use Property::*;
        Some(match self.map {
            SettingsMap::FullRecords => match property {
                CleanedAir => full_records::Cell::PURIFY_VOLUME.index(),
                RunningSeconds => full_records::Cell::USE_TIME.index(),
                Country => full_records::Cell::COUNTRY.index(),
                TemperatureUnit => full_records::Cell::TEMP_UNIT.index(),
                Pm25Sum | Pm25Samples => return None,
            },
            SettingsMap::CompactRecords => return None,
            SettingsMap::FourRecords => match property {
                CleanedAir => mb5_vb4::CLEANED_AIR,
                Pm25Sum => mb5_vb4::PM25_SUM,
                Pm25Samples => mb5_vb4::PM25_SAMPLES,
                Country => mb5_vb4::COUNTRY,
                TemperatureUnit => mb5_vb4::TEMP_UNIT,
                RunningSeconds => return None,
            },
            SettingsMap::GasRecords => match property {
                CleanedAir => za1::CLEANED_AIR,
                Pm25Sum => za1::PM25_SUM,
                Pm25Samples => za1::PM25_SAMPLES,
                RunningSeconds => za1::USE_TIME,
                Country | TemperatureUnit => return None,
            },
        })
    }

    fn has_four_marker(image: &[u8]) -> bool {
        image[MARKER_OFFSET..MARKER_OFFSET + FOUR_MARKER.len()] == FOUR_MARKER
    }

    /// Whether a buffer contains the mapped prefix and, where known, the full marker.
    #[must_use]
    pub fn matches(self, image: &[u8]) -> bool {
        image.len() >= self.prefix_len()
            && match self.map {
                SettingsMap::FullRecords => full_records::recognises(image),
                SettingsMap::FourRecords => Self::has_four_marker(image),
                SettingsMap::GasRecords | SettingsMap::CompactRecords => {
                    !Self::has_four_marker(image) && !full_records::has_marker(image)
                }
            }
    }

    /// The original range for a mapped field, including read-only records.
    #[must_use]
    pub fn bytes(self, image: &[u8], slot: usize) -> Option<&[u8]> {
        if !self.matches(image) {
            return None;
        }
        let field = self.field(slot)?;
        let start = usize::from(field.address);
        image.get(start..start + usize::from(field.width))
    }

    /// Read one explicitly mapped scalar, respecting its width.
    #[must_use]
    pub fn read(self, image: &[u8], slot: usize) -> Option<u32> {
        self.decode(slot, self.bytes(image, slot)?)
    }

    /// Patch one scalar in a RAM image. Unknown, overlapping and read-only
    /// fields stay unchanged, as do neighbors of one-byte settings.
    #[must_use]
    pub fn write(self, image: &mut [u8], slot: usize, value: u32) -> bool {
        let Some(field) = self.field(slot) else {
            return false;
        };
        if !field.writable || field.width > 4 || !self.matches(image) {
            return false;
        }
        let start = usize::from(field.address);
        let Some(bytes) = image.get_mut(start..start + usize::from(field.width)) else {
            return false;
        };
        self.encode(slot, value, bytes)
    }

    /// The six gas words exist only in the Smartmi map.
    #[must_use]
    #[inline(always)]
    pub const fn has_gas_history(self) -> bool {
        matches!(self.map, SettingsMap::GasRecords)
    }

    /// Read the six-word state without decoding or rounding its floats.
    #[must_use]
    pub fn gas_state(self, image: &[u8]) -> Option<[u8; 24]> {
        if !self.has_gas_history() {
            return None;
        }
        image.get(GAS_OFFSET..GAS_OFFSET + 24)?.try_into().ok()
    }

    /// Update the six gas words together within one 32-byte page in RAM.
    #[must_use]
    pub fn write_gas_state(self, image: &mut [u8], state: &[u8; 24]) -> bool {
        if !self.has_gas_history() {
            return false;
        }
        let Some(out) = image.get_mut(GAS_OFFSET..GAS_OFFSET + 24) else {
            return false;
        };
        out.copy_from_slice(state);
        true
    }
}

impl Codec for Layout {
    fn recognises(&self, image: &[u8]) -> bool {
        self.matches(image)
    }
    #[inline(always)]
    fn ordered_write(&self, slot: usize) -> bool {
        self.mirrors_filter()
            && (slot == full_records::Cell::FILTER_USE.index()
                || full_records::FILTER_ID_RECORD.contains(&slot))
    }
    #[inline(always)]
    fn record(&self, slot: usize) -> Option<&'static [usize]> {
        match self.map {
            SettingsMap::FullRecords if full_records::FILTER_ID_RECORD.contains(&slot) => {
                Some(&full_records::FILTER_ID_RECORD)
            }
            SettingsMap::GasRecords if GAS_SLOTS.contains(&slot) => Some(&GAS_SLOTS),
            _ => None,
        }
    }

    fn field(&self, slot: usize) -> Option<Field> {
        let (address, width, writable) = (self.field_at)(slot)?;
        Some(Field {
            address,
            width,
            writable,
        })
    }
}
