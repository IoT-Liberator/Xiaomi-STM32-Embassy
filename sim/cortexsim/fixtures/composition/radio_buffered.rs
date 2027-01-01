//! Buffered DirectRpm property binding for the synthetic controller.
use super::{Protocol, numeric};

#[cfg(full_catalogue)]
use crate::catalogue::mb4::protocol;
#[cfg(not(full_catalogue))]
#[path = "../mb4/protocol.rs"]
mod protocol;

static RADIO: numeric::NumericProperties = numeric::NumericProperties {
    properties: protocol::PROFILE.properties,
    radio_id: "example.airpurifier.synth",
    ble: protocol::PROFILE.ble,
    poll_ms: protocol::PROFILE.poll_ms,
    radio_info: numeric::RadioInfo::Clock,
};

pub const PROTOCOL: Protocol = Protocol::Numeric(numeric::Session::Buffered(&RADIO));
