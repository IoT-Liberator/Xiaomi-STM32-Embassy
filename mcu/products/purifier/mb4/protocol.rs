//! Factory numeric property layout and report schedule.
use super::super::numeric::{PropertyLayout, ProtocolProfile};
/// Radio identity, property mapping and timing for mb4.
pub const PROFILE: ProtocolProfile = ProtocolProfile {
    properties: PropertyLayout::DirectRpm,
    announce_ms: 2270,
    poll_ms: 140,
    first_network_ms: 2450,
    network_interval_ms: 2080,
    cloud_snapshot_ms: Some((6000, 3100)),
    power_on_report_ms: 100,
    request_country: false,
    report_warmup_ms: 22_120,
    radio_id: "zhimi.airpurifier.mb4",
    ble: (2819, 1234),
    stock_version: "0006",
};
