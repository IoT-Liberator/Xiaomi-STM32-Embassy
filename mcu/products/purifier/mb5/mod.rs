//! Xiaomi Smart Air Purifier 4. Wiring and clock selection in boards/purifier/mb5_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
/// Settings and wear records use the selected codec in crates/purifier-storage.
/// See apps/purifier/src/storage for startup reads, tag reconciliation and writes.
/// Complete product declaration for the Xiaomi Smart Air Purifier 4.
pub const PRODUCT: Product = {
    let board = &crate::boards::MB5_BOARD;
    Product {
        identity: Identity {
            id: "mb5",
            name: "Xiaomi Smart Air Purifier 4",
            model_number: Evidence::Unknown,
        },
        board,
        loader: &crate::boot::PAGE_MARK_32K,
        execution: Execution::AsyncTasks,
        inputs: Inputs::Panel(Controls::ThreeKeys),
        ui: Ui::Oled(Artwork::Four),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        drive: crate::motor::Drive::Timer(motor::drive(board)),
        treatment: crate::wire::Treatment {
            ionizer: true,
            ..crate::wire::Treatment::NONE
        },
        sht4x_conversion: crate::sensors::Sht4xConversion::WholePercent,
        filter_lifetime: purifier_core::filter::Lifetime::floor_used(EXTENDED_FILTER_HOURS),
        storage: Storage::Records(SettingsMap::FourRecords),
        outputs: outputs::OUTPUTS,
    }
};
