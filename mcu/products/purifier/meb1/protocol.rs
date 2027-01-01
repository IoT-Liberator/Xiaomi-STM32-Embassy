//! Factory property addresses and radio behavior.
use crate::protocol::*;
/// Radio identity, property mapping and timing for meb1.
pub const PROFILE: Profile = Profile {
    unreported: ELITE_QUIET,
    h44_min: 1,
    h44_max: 600,
    radio_info: RadioInfo::MacAndCountry,
    reporting: ReportStyle::ParticleBand,
    notifications: Notifications::CloudOffFirst,
    door_opened_event: Some((9, 4)),
    grille_opened_event: None,
    actions: [Some((2, 1)), Some((9, 1)), Some((9, 2)), None],
    factory_poll_ms: 200,
    // After power-on, nominal interval from quiet stock simulator runs.
    active_poll_ms: Some(216),
    ..mapped(
        "zhimi.airp.meb1",
        VersionFirst {
            echo_off: true,
            ble: Some(7979),
        },
        ELITE,
        controls(&super::motor::SPEEDS, false),
    )
};

const ELITE: Bindings = &[
    ((2, 5), Preset),
    ((14, 1), Favorite),
    ((3, 8), ModelSpecific(ModelProperty::Index)),
    ((3, 9), ModelSpecific(ModelProperty::Band)),
    ((2, 6), ModelSpecific(ModelProperty::Plasma)),
    ((2, 7), ModelSpecific(ModelProperty::Uv)),
    ((15, 1), ModelSpecific(ModelProperty::Units)),
];
/// Elite: areas for its fifteen favorite levels.
const ELITE_AREAS: &str =
    "7~13,11~19,14~24,16~28,19~33,22~38,25~43,27~47,30~52,33~58,35~61,37~63,38~65,40~69,42~72";
const ELITE_QUIET: Bindings = &[
    ((9, 8), ModelSpecific(ModelProperty::ResetCause)),
    ((9, 10), ModelSpecific(ModelProperty::Fixed(0))),
    ((9, 11), ModelSpecific(ModelProperty::RadioCountry)),
    ((9, 12), ModelSpecific(ModelProperty::Text(ELITE_AREAS))),
    ((10, 1), ModelSpecific(ModelProperty::SetUsedHours)),
    ((11, 4), ModelSpecific(ModelProperty::AirHold)),
    ((12, 1), ModelSpecific(ModelProperty::TagUidText)),
    ((12, 3), ModelSpecific(ModelProperty::TagProduct)),
];
