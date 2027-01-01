//! Factory numeric property layout and report schedule.
use super::super::numeric::{PropertyLayout, ProtocolProfile};
/// Radio identity, property mapping and timing for rmb1.
pub const PROFILE: ProtocolProfile = ProtocolProfile {
    properties: PropertyLayout::Indexed,
    announce_ms: 2290,
    poll_ms: 200,
    first_network_ms: 5150,
    network_interval_ms: 5100,
    cloud_snapshot_ms: None,
    power_on_report_ms: 500,
    request_country: true,
    report_warmup_ms: 0,
    radio_id: "zhimi.airp.rmb1",
    ble: (5251, 58),
    stock_version: "0058",
};
