//! Factory property addresses and radio behavior.
use super::super::protocol::*;
/// Radio identity, property mapping and timing for mb5.
pub const PROFILE: Profile = Profile {
    open_contact_reply: miio_device::profile::OpenContactReply::Refuse,
    fault_encoding: FaultEncoding::SensorAndFilter,
    unreported: FOUR_QUIET,
    filter_days_limit: Some(super::super::FILTER_HOURS_MB5_VB4 / 24),
    command_slot_ms: 0,
    ..mapped(
        "zhimi.airp.mb5",
        VersionFirst {
            echo_off: false,
            ble: Some(5318),
        },
        FOUR,
        controls(&super::motor::SPEEDS, true),
    )
};
