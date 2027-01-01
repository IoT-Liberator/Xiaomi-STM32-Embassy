//! Synthetic composition. This file is registered only in a private trial.
use super::*;

#[path = "../mb3/motor.rs"]
pub mod motor;
#[path = "../mb3/outputs.rs"]
pub(crate) mod outputs;
#[path = "../mb4/protocol.rs"]
pub mod protocol;

static RADIO: numeric::NumericProperties = numeric::NumericProperties {
    properties: protocol::PROFILE.properties,
    radio_id: "example.airpurifier.synth",
    ble: protocol::PROFILE.ble,
    poll_ms: protocol::PROFILE.poll_ms,
    radio_info: numeric::RadioInfo::Clock,
};

/// Source declaration used only in the isolated simulator trial.
pub const PRODUCT: Product = Product {
    identity: Identity {
        id: "synth",
        name: "Synthetic purifier composition",
        model_number: Evidence::Unknown,
    },
    board: &crate::boards::AC_M6_B01,
    loader: &crate::boot::XIAOMI_NATIVE_SLOT,
    execution: Execution::AsyncTasks,
    inputs: Inputs::Panel(Controls::TouchAndRear),
    ui: Ui::Oled(Artwork::ThreeH),
    motor: &motor::SPEEDS,
    protocol: Protocol::Numeric(numeric::Session::Buffered(&RADIO)),
    drive: motor::DRIVE,
    treatment: crate::wire::Treatment::NONE,
    filter_lifetime: purifier_core::filter::Lifetime::floor_remaining(3500),
    storage: Storage::Records(SettingsMap::FullRecords),
    outputs: outputs::OUTPUTS,
};
