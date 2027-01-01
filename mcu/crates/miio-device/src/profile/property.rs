//! What a property of a model means, apart from its address. A [`super::Profile`] binds addresses to
//! these, the link of the controller asks for the meaning of an address the host writes.

/// Common logical fields. Unimplemented addresses have no binding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(missing_docs)]
pub enum Field {
    Power,
    Fault,
    Null,
    StallFault,
    Mode,
    Preset,
    Favorite,
    Pm25,
    Humidity,
    Temperature,
    TemperatureTenths,
    FilterLife,
    FilterHours,
    Buzzer,
    ChildLock,
    Brightness,
    MotorRpm,
    TargetRpm,
    Door,
    ModelSpecific(ModelProperty),
    Stored(super::Address),
    DisplayOn,
}

impl Field {
    /// Factory radios read motor feedback on demand.
    pub(crate) const fn needs_probe_for_report(self) -> bool {
        matches!(self, Self::MotorRpm | Self::TargetRpm | Self::Door)
    }
}

/// Additional values kept out of the v17 wire cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelProperty {
    /// Coarse particle index, no mass unit.
    Index,
    /// PM classification (0..5).
    Band,
    /// Smartmi gas quality index.
    Gas,
    /// Local Smartmi gesture control.
    Gestures,
    /// Display temperature units.
    Units,
    /// Plasma of the Elite.
    Plasma,
    /// UV lamp of the Elite.
    Uv,
    /// Ionizer of 4 and 4 Pro.
    Ionizer,
    /// Days until the filter is worn.
    FilterDays,
    /// Speed of Favorite mode.
    FavoriteRpm,
    /// Favorite level, or one past the last when no level has the speed.
    FavoriteLevel,
    /// Band 1 to 3 of the requested speed. A write selects Manual at that level.
    SpeedBand,
    /// Manual level. A write also selects Manual.
    ManualLevel,
    /// Filter tag UID, last byte first.
    TagUid,
    /// One of the tag's pages 4 to 7, counted from 0.
    TagPage(u8),
    /// Tag page 5 read as a decimal number.
    TagProduct,
    /// Why the controller started: 0 power, 1 software, 3 watchdog.
    ResetCause,
    /// Dialling code of the country, -1 until the host has written one.
    Country,
    /// Two letters returned by the radio's `country_code` query, packed in wire order.
    RadioCountry,
    /// Observed GET reply for an address with no known writable setting.
    Fixed(i32),
    /// Band of PM2.5 alone, 0 to 5.
    PmBand,
    /// Seconds left of what the host wrote.
    AirHold,
    /// Room areas in square metres for each favorite level.
    Areas,
    /// Cleaned air, m³.
    Volume,
    /// Seconds switched on.
    RunningSeconds,
    /// Mean PM2.5 of the samples taken every five minutes.
    MeanPm25,
    /// Used filter hours, read and set.
    UsedHours,
    /// The same, only set.
    SetUsedHours,
    /// Hours a filter lasts.
    FilterHoursMax(u16),
    /// Filter tag UID in its own order, two capital digits per byte.
    TagUidText,
    /// Page 4 + n of the tag, last byte first.
    TagPageBack(u8),
    /// A list that is the same on every unit.
    Text(&'static str),
}
