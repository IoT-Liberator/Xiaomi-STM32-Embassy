//! Smartmi Air Purifier. Wiring and clock selection in boards/purifier/za1_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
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
        ui: Ui::Oled(Panel {
            artwork: Artwork::Smartmi,
            controls: Controls::SerialGestures,
        }),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        equipment: Equipment::Controlled(&Controlled {
            drive: motor::drive(board),
            treatment: crate::wire::Treatment::NONE,
            settings: SettingsMap::GasRecords,
            outputs: outputs::OUTPUTS,
        }),
    }
};

/// Runtime projection for the control loop and the host protocol.
pub static CONTROL: crate::wire::Product = PRODUCT.control(Model::Za1);
