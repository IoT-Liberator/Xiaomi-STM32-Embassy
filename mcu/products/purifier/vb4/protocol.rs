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

const PRO: Bindings = &[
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
const PRO_QUIET: Bindings = &[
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
