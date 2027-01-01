//! Factory property addresses and radio behavior.
use crate::protocol::*;
/// Radio identity, property mapping and timing for vb4.
pub const PROFILE: Profile = Profile {
    open_contact_reply: miio_device::profile::OpenContactReply::Refuse,
    fault_encoding: FaultEncoding::SensorAndFilter,
    unreported: PRO_QUIET,
    filter_days_limit: Some(crate::catalogue::EXTENDED_FILTER_HOURS / 24),
    reporting: ReportStyle::FilterDetails,
    ..mapped(
        "zhimi.airp.vb4",
        VersionFirst {
            echo_off: false,
            ble: Some(4589),
        },
        PRO,
        controls(&super::motor::SPEEDS, true),
    )
};
