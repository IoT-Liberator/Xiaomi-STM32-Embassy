//! Mi Air Purifier 3H. Wiring and clock selection in boards/purifier/ac_m6_b01.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
/// Settings and wear records use the selected codec in crates/purifier-storage.
/// See apps/purifier/src/storage for startup reads, tag reconciliation and writes.
/// Complete product declaration for the Mi Air Purifier 3H.
pub const PRODUCT: Product = {
    let board = &crate::boards::AC_M6_B01;
    Product {
        identity: Identity {
            id: "mb3",
            name: "Mi Air Purifier 3H",
            model_number: Evidence::Confirmed("AC-M6-SC"),
        },
        board,
        loader: &crate::boot::XIAOMI_NATIVE_SLOT,
        execution: Execution::AsyncTasks,
        inputs: Inputs::Panel(Controls::TouchAndRear),
        ui: Ui::Oled(Artwork::ThreeH),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        drive: motor::DRIVE,
        treatment: crate::wire::Treatment::NONE,
        sht4x_conversion: crate::sensors::Sht4xConversion::WholePercent,
        filter_lifetime: purifier_core::filter::Lifetime::floor_remaining(3500),
        storage: Storage::Records(SettingsMap::FullRecords),
        outputs: outputs::OUTPUTS,
    }
};
