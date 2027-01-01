//! Sparse EEPROM contracts. The product binds the preferences and filter
//! records independently of the radio's property addresses and units.

/// Record formats on a board with a sparse EEPROM.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SparseLayout {
    /// Settings offsets, encodings and integrity checks.
    pub preferences: PreferenceMap,
    /// Counter offset, time unit and integrity check.
    pub filter: FilterRecord,
}

/// Physical layout of user preferences.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PreferenceMap {
    /// One or two payload bytes followed by a little-endian CRC-16.
    CrcRecords,
    /// One byte per preference, without checksums.
    ByteCells,
}

/// Persistent representation of weighted filter use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterRecord {
    /// Little-endian minutes with CRC-16 at 0xe0.
    MinutesWithCrc,
    /// Little-endian seconds at 0x0d. An erased record means exhausted.
    Seconds,
}

/// Meaning of a decoded setting. RPM and level encode the same Favorite
/// request, so either can supersede an earlier value during startup.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Preference {
    /// Operating mode.
    Mode,
    /// Audible feedback.
    Buzzer,
    /// Panel level.
    Brightness,
    /// Explicit Favorite speed.
    FavoriteRpm,
    /// Favorite level in the configured speed table.
    FavoriteLevel,
    /// Panel lock.
    ChildLock,
    /// Temperature scale.
    TemperatureUnit,
}
