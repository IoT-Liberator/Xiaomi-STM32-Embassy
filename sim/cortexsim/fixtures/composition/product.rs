//! Synthetic composition. This file is registered only in a private trial.
use super::*;

// Host tools already have the fitted product. The selected ARM build
// includes only these data modules from it.
#[cfg(full_catalogue)]
use crate::catalogue::mb3::{motor, outputs};
#[cfg(not(full_catalogue))]
#[path = "../mb3/motor.rs"]
mod motor;
#[cfg(not(full_catalogue))]
#[path = "../mb3/outputs.rs"]
mod outputs;
mod radio;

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
    protocol: radio::PROTOCOL,
    drive: motor::DRIVE,
    treatment: crate::wire::Treatment::NONE,
    sht4x_conversion: crate::sensors::Sht4xConversion::WholePercent,
    filter_lifetime: purifier_core::filter::Lifetime::floor_remaining(3500),
    storage: Storage::Records(SettingsMap::FullRecords),
    outputs: outputs::OUTPUTS,
};
