//! Shared MIIO property bindings and registration helpers.
pub use miio_device::profile::Bindings;
pub use miio_device::profile::Profile;
pub use miio_device::profile::Startup::VersionFirst;
pub use miio_device::profile::ranges::Controls;
pub use miio_device::profile::{
    Dialect, FaultEncoding, Field::*, ModelProperty, Notifications, RadioInfo, ReportStyle,
};
use purifier_core::profile::SpeedProfile;

/// A buffered receiver can hold one complete MIIO request, including CR,
/// while the control task services other inputs.
pub const BUFFERED_RADIO_RX_BYTES: usize = miio_device::LINE_MAX + 1;
/// The buffered UART requires the entire write to fit. The longest reply
/// includes the terminating CR.
pub const BUFFERED_RADIO_TX_BYTES: usize = miio_device::LINE_MAX + 1;

/// Property group shared by radios with particles at 3:4.
const PM25_AT_3_4: Bindings = &[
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
/// Fan, filter and indicator fields shared by the 4 series.
pub const FOUR: Bindings = &[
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

/// Read but never reported. On 4, tag page 5 is hex as well.
pub const FOUR_QUIET: Bindings = &[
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

/// Settable ranges derived from the active speed calibration.
pub const fn controls(speeds: &SpeedProfile, direct_rpm: bool) -> Controls {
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

/// Protocol with power at 2:1, mode at 2:4 and particles at 3:4.
pub const fn mapped(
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
        display: true,
        inverted_brightness: false,
        pm_limit: 1000,
        hours_limit: 65000,
        filter_days_limit: None,
        h44_min: 0,
        h44_max: 1000,
        radio_info: RadioInfo::Mac,
        reporting: ReportStyle::Filter,
        notifications: Notifications::Always,
        open_contact_reply: miio_device::profile::OpenContactReply::Acknowledge,
        door_opened_event: Some((9, 3)),
        grille_opened_event: Some((9, 4)),
        locked_key_event: Some((9, 2)),
        filter_spent_event: Some((9, 5)),
        motor_stalled_event: Some((9, 1)),
        actions: [Some((2, 1)), Some((9, 1)), Some((9, 2)), Some((4, 1))],
        takes_update_words: true,
    }
}
