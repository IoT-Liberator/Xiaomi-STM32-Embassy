//! Smartmi Air Purifier. Wiring and clock selection in boards/purifier/za1_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
/// Settings and wear records use the selected codec in crates/purifier-storage.
/// See apps/purifier/src/storage for startup reads, tag reconciliation and writes.
/// Complete product declaration for the Smartmi Air Purifier.
pub const PRODUCT: Product = {
    let board = &crate::boards::ZA1_BOARD;
    Product {
        identity: Identity {
            id: "za1",
            name: "Smartmi Air Purifier",
            model_number: Evidence::Unknown,
        },
        board,
        loader: &crate::boot::PAGE_MARK_8K,
        execution: Execution::AsyncTasks,
        inputs: Inputs::Panel(Controls::SerialGestures),
        ui: Ui::Oled(Artwork::Smartmi),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        drive: crate::motor::Drive::Timer(motor::drive(board)),
        treatment: crate::wire::Treatment::NONE,
        sht4x_conversion: crate::sensors::Sht4xConversion::WholePercent,
        filter_lifetime: purifier_core::filter::Lifetime::floor_remaining(3500),
        storage: Storage::Records(SettingsMap::GasRecords),
        outputs: outputs::OUTPUTS,
    }
};
