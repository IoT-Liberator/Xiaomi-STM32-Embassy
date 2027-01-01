//! Xiaomi Smart Air Purifier Elite. Wiring and clock selection in boards/purifier/meb1_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
/// Settings and wear records use the selected codec in crates/purifier-storage.
/// See apps/purifier/src/storage for startup reads, tag reconciliation and writes.
/// Complete product declaration for the Xiaomi Smart Air Purifier Elite.
pub const PRODUCT: Product = {
    let board = &crate::boards::MEB1_BOARD;
    Product {
        identity: Identity {
            id: "meb1",
            name: "Xiaomi Smart Air Purifier Elite",
            model_number: Evidence::Inferred("Y-600"),
        },
        board,
        loader: &crate::boot::APPLICATION_RECEIVER,
        execution: Execution::AsyncTasks,
        inputs: Inputs::Panel(Controls::FourKeys),
        ui: Ui::Oled(Artwork::Elite),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        drive: crate::motor::Drive::Timer(motor::drive(board)),
        treatment: crate::wire::Treatment {
            plasma: true,
            uv: true,
            ..crate::wire::Treatment::NONE
        },
        sht4x_conversion: crate::sensors::Sht4xConversion::MilliUnits,
        filter_lifetime: purifier_core::filter::Lifetime::floor_used(8200),
        storage: Storage::Records(SettingsMap::CompactRecords),
        outputs: outputs::OUTPUTS,
    }
};
