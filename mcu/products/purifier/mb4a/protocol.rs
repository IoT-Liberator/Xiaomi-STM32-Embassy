//! Factory numeric property layout and report schedule.
use super::super::numeric::{PropertyLayout, ProtocolProfile};
/// Radio identity, property mapping and timing for mb4a.
pub const PROFILE: ProtocolProfile = ProtocolProfile {
    properties: PropertyLayout::DirectRpm,
    announce_ms: 2290,
    poll_ms: 180,
    first_network_ms: 2530,
    network_interval_ms: 2000,
    cloud_snapshot_ms: Some((6100, 2940)),
    power_on_report_ms: 140,
    request_country: true,
    report_warmup_ms: 12_220,
    radio_id: "zhimi.airp.mb4a",
    ble: (4692, 1234),
    stock_version: "0012",
};
