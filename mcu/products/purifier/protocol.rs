//! Shared MIIO property bindings and registration helpers.
#[cfg(any(product = "meb1", product = "mb5", product = "vb4"))]
use miio_device::profile::Bindings;
#[cfg(any(product = "meb1", product = "mb5", product = "vb4", product = "za1"))]
pub(super) use miio_device::profile::Profile;
#[cfg(any(product = "meb1", product = "mb5", product = "vb4", product = "za1"))]
pub(super) use miio_device::profile::Startup::VersionFirst;
pub(super) use miio_device::profile::ranges::Controls;
#[cfg(any(product = "meb1", product = "mb5", product = "vb4", product = "za1"))]
pub(super) use miio_device::profile::{
    Dialect, FaultEncoding, Field::*, ModelProperty, Notifications, RadioInfo, ReportStyle,
};
use purifier_core::profile::SpeedProfile;

#[cfg(any(product = "meb1", product = "mb5", product = "vb4"))]
pub(super) const PM25_AT_3_4: Bindings = &[
    ((2, 1), Power),
    ((2, 2), Fault),
    ((2, 4), Mode),
    ((3, 1), Humidity),
    ((3, 4), Pm25),
    ((3, 7), Temperature),
    ((4, 1), FilterLife),
    ((4, 3), FilterHours),
    ((6, 1), Buzzer),
    ((8, 1), ChildLock),
    ((9, 1), MotorRpm),
    ((13, 2), Brightness),
];
#[cfg(any(product = "mb5", product = "vb4"))]
pub(super) const FOUR: Bindings = &[
    ((2, 5), ModelSpecific(ModelProperty::SpeedBand)),
    ((9, 4), TargetRpm),
    ((9, 5), ModelSpecific(ModelProperty::FavoriteLevel)),
    ((9, 6), Door),
    ((9, 9), ModelSpecific(ModelProperty::ManualLevel)),
    ((2, 6), ModelSpecific(ModelProperty::Ionizer)),
    ((14, 1), ModelSpecific(ModelProperty::Units)),
    ((4, 4), ModelSpecific(ModelProperty::FilterDays)),
    ((9, 2), ModelSpecific(ModelProperty::FavoriteRpm)),
    ((12, 1), ModelSpecific(ModelProperty::TagUid)),
];
#[cfg(product = "vb4")]
pub(super) const PRO: Bindings = &[
    FOUR[0],
    FOUR[1],
    FOUR[2],
    FOUR[3],
    FOUR[4],
    ((15, 1), ModelSpecific(ModelProperty::FavoriteLevel)),
    ((2, 6), ModelSpecific(ModelProperty::Ionizer)),
    ((14, 1), ModelSpecific(ModelProperty::Units)),
    ((3, 8), ModelSpecific(ModelProperty::Index)),
    ((3, 9), ModelSpecific(ModelProperty::Band)),
    ((4, 4), ModelSpecific(ModelProperty::FilterDays)),
    ((9, 2), ModelSpecific(ModelProperty::FavoriteRpm)),
    ((12, 1), ModelSpecific(ModelProperty::TagUid)),
    ((12, 3), ModelSpecific(ModelProperty::TagProduct)),
];
#[cfg(product = "meb1")]
pub(super) const ELITE: Bindings = &[
    ((2, 5), Preset),
    ((14, 1), Favorite),
    ((3, 8), ModelSpecific(ModelProperty::Index)),
    ((3, 9), ModelSpecific(ModelProperty::Band)),
    ((2, 6), ModelSpecific(ModelProperty::Plasma)),
    ((2, 7), ModelSpecific(ModelProperty::Uv)),
    ((15, 1), ModelSpecific(ModelProperty::Units)),
];

/// Read but never reported. On 4, tag page 5 is hex as well.
#[cfg(any(product = "mb5", product = "vb4"))]
pub(super) const FOUR_QUIET: Bindings = &[
    ((12, 2), ModelSpecific(ModelProperty::TagPage(0))),
    ((12, 3), ModelSpecific(ModelProperty::TagPage(1))),
    ((12, 4), ModelSpecific(ModelProperty::TagPage(2))),
    ((12, 5), ModelSpecific(ModelProperty::TagPage(3))),
    ((9, 8), ModelSpecific(ModelProperty::ResetCause)),
    ((9, 10), ModelSpecific(ModelProperty::Country)),
    ((11, 3), ModelSpecific(ModelProperty::PmBand)),
    ((11, 4), ModelSpecific(ModelProperty::AirHold)),
    ((10, 1), ModelSpecific(ModelProperty::UsedHours)),
    ((11, 1), ModelSpecific(ModelProperty::Volume)),
    ((11, 2), ModelSpecific(ModelProperty::MeanPm25)),
    ((9, 11), ModelSpecific(ModelProperty::Fixed(0))),
];
/// Elite: areas for its fifteen favorite levels.
#[cfg(product = "meb1")]
pub(super) const ELITE_AREAS: &str =
    "7~13,11~19,14~24,16~28,19~33,22~38,25~43,27~47,30~52,33~58,35~61,37~63,38~65,40~69,42~72";
#[cfg(product = "meb1")]
pub(super) const ELITE_QUIET: Bindings = &[
    ((9, 8), ModelSpecific(ModelProperty::ResetCause)),
    ((9, 10), ModelSpecific(ModelProperty::Fixed(0))),
    ((9, 11), ModelSpecific(ModelProperty::RadioCountry)),
    ((9, 12), ModelSpecific(ModelProperty::Text(ELITE_AREAS))),
    ((10, 1), ModelSpecific(ModelProperty::SetUsedHours)),
    ((11, 4), ModelSpecific(ModelProperty::AirHold)),
    ((12, 1), ModelSpecific(ModelProperty::TagUidText)),
    ((12, 3), ModelSpecific(ModelProperty::TagProduct)),
];
#[cfg(product = "vb4")]
pub(super) const PRO_QUIET: Bindings = &[
    FOUR_QUIET[0],
    FOUR_QUIET[2],
    FOUR_QUIET[3],
    FOUR_QUIET[4],
    FOUR_QUIET[5],
    FOUR_QUIET[6],
    FOUR_QUIET[7],
    FOUR_QUIET[8],
    FOUR_QUIET[9],
    FOUR_QUIET[10],
    ((9, 11), ModelSpecific(ModelProperty::Fixed(-1))),
    ((9, 12), ModelSpecific(ModelProperty::Areas)),
];

pub(super) const fn controls(speeds: &SpeedProfile, direct_rpm: bool) -> Controls {
    use purifier_core::{FAN_LEVEL_MAX, FAN_LEVEL_MIN, FAVORITE_RPM};
    Controls {
        manual_levels: if speeds.manual_rpm.is_some() {
            Some((FAN_LEVEL_MIN, FAN_LEVEL_MAX))
        } else {
            None
        },
        // The controller validates at most fifteen levels from this static table.
        favorite_level_max: speeds.favorite_rpm.len().saturating_sub(1) as u8,
        favorite_rpm: if direct_rpm {
            Some((*FAVORITE_RPM.start(), *FAVORITE_RPM.end()))
        } else {
            None
        },
        brightness_max: purifier_core::BRIGHTNESS_MAX,
    }
}

// Protocol with power at 2:1, mode at 2:4 and particles at 3:4.
#[cfg(any(product = "meb1", product = "mb5", product = "vb4"))]
pub(super) const fn mapped(
    model: &'static str,
    startup: miio_device::profile::Startup,
    extra: Bindings,
    controls: Controls,
) -> Profile {
    Profile {
        model,
        startup,
        dialect: Dialect::Mapped,
        fault_encoding: FaultEncoding::Sensor,
        factory_poll_ms: 140,
        command_slot_ms: 100,
        active_poll_ms: None,
        properties: (PM25_AT_3_4, extra),
        unreported: &[],
        controls,
        rpm_limit: u16::MAX,
        inverted_brightness: false,
        pm_limit: 1000,
        hours_limit: 65000,
        filter_days_limit: None,
        h44_min: 0,
        h44_max: 1000,
        radio_info: RadioInfo::Mac,
        reporting: ReportStyle::Filter,
        notifications: Notifications::Always,
        door_opened_event: Some((9, 3)),
        grille_opened_event: Some((9, 4)),
        locked_key_event: (9, 2),
        filter_spent_event: (9, 5),
        motor_stalled_event: Some((9, 1)),
        actions: [Some((2, 1)), Some((9, 1)), Some((9, 2)), Some((4, 1))],
        takes_update_words: true,
    }
}
