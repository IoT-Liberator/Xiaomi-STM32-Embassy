//! Factory property addresses and radio behavior.
use super::super::protocol::*;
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
