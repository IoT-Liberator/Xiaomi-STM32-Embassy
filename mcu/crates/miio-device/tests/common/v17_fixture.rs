//! Independent fixture for the stock v17 contract exercised by the UART tests.
use super::miio_device;
use Field::{
    Brightness, Buzzer, ChildLock, DisplayOn, Door, Fault, Favorite, FilterHours, FilterLife,
    Humidity, Mode, MotorRpm, Pm25, Power, Preset, TargetRpm, Temperature,
};
use miio_device::profile::{
    Address, Bindings, Dialect, FaultEncoding, Field, Notifications, Profile, RadioInfo,
    ReportStyle, Startup, ranges,
};

const fn stored(siid: u16, piid: u16) -> (Address, Field) {
    ((siid, piid), Field::Stored((siid, piid)))
}

const REPORT: Bindings = &[
    ((2, 2), Power),
    ((2, 5), Mode),
    ((2, 4), Preset),
    ((10, 10), Favorite),
    ((3, 6), Pm25),
    ((3, 7), Humidity),
    ((3, 8), Temperature),
    ((2, 1), Fault),
    ((4, 3), FilterLife),
    ((4, 5), FilterHours),
    ((7, 1), ChildLock),
    ((6, 1), Brightness),
    ((5, 1), Buzzer),
    stored(12, 1),
    stored(13, 1),
    stored(13, 6),
    stored(14, 1),
    stored(15, 9),
    ((15, 10), Preset),
    stored(15, 12),
];

/// Addresses present in the GET cache but absent from `properties_changed`.
const QUIET: Bindings = &[
    ((6, 6), DisplayOn),
    stored(9, 1),
    stored(9, 2),
    stored(10, 1),
    stored(10, 2),
    stored(10, 3),
    stored(10, 4),
    stored(10, 5),
    stored(10, 6),
    stored(10, 7),
    ((10, 8), MotorRpm),
    ((10, 9), TargetRpm),
    stored(13, 2),
    stored(13, 3),
    stored(13, 4),
    stored(13, 5),
    stored(13, 7),
    stored(13, 8),
    stored(13, 9),
    stored(14, 2),
    stored(14, 3),
    stored(14, 4),
    stored(14, 5),
    stored(15, 1),
    stored(15, 2),
    stored(15, 3),
    stored(15, 4),
    ((15, 5), Door),
    stored(15, 6),
    stored(15, 8),
    stored(15, 11),
];

pub const V17_FIXTURE: Profile = Profile {
    model: "zhimi.airpurifier.mb3",
    radio_info: RadioInfo::Clock,
    factory_poll_ms: 180,
    command_slot_ms: 100,
    active_poll_ms: None,
    reporting: ReportStyle::PowerMode,
    notifications: Notifications::Always,
    startup: Startup::BleBeforeVersion(1182),
    dialect: Dialect::V17,
    fault_encoding: FaultEncoding::Priority,
    properties: (REPORT, &[]),
    unreported: QUIET,
    controls: ranges::Controls {
        manual_levels: Some((1, 3)),
        favorite_level_max: 14,
        favorite_rpm: None,
        brightness_max: 2,
    },
    rpm_limit: 3000,
    display: true,
    inverted_brightness: true,
    pm_limit: 600,
    h44_min: 0,
    h44_max: 600,
    hours_limit: 10000,
    filter_days_limit: None,
    open_contact_reply: miio_device::profile::OpenContactReply::Acknowledge,
    door_opened_event: Some((9, 2)),
    grille_opened_event: None,
    filter_spent_event: Some((9, 1)),
    locked_key_event: Some((8, 1)),
    motor_stalled_event: None,
    actions: [Some((8, 1)), Some((8, 2)), None, None],
    takes_update_words: false,
};
