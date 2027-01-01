//! Timed Factory session for the synthetic controller.
use super::{Protocol, numeric};

#[cfg(full_catalogue)]
use crate::catalogue::mb4::protocol;
#[cfg(not(full_catalogue))]
#[path = "../mb4/protocol.rs"]
mod protocol;

static RADIO: numeric::ProtocolProfile = numeric::ProtocolProfile {
    radio_id: "example.airpurifier.synth",
    ..protocol::PROFILE
};

pub const PROTOCOL: Protocol = Protocol::Numeric(numeric::Session::Factory(&RADIO));
