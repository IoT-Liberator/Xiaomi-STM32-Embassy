//! Xiaomi Smart Air Purifier 4. Wiring and clock selection in boards/purifier/mb5_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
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
        ui: Ui::Oled(Panel {
            artwork: Artwork::Four,
            controls: Controls::ThreeKeys,
        }),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        equipment: Equipment::Controlled(&Controlled {
            drive: motor::drive(board),
            treatment: crate::wire::Treatment {
                ionizer: true,
                ..crate::wire::Treatment::NONE
            },
            settings: SettingsMap::FourRecords,
            outputs: outputs::OUTPUTS,
        }),
    }
};

/// Runtime projection for the control loop and the host protocol.
pub static CONTROL: crate::wire::Product = PRODUCT.control(Model::Mb5);
