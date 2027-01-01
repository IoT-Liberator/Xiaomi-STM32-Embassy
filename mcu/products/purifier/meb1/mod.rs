//! Xiaomi Smart Air Purifier Elite. Wiring and clock selection in boards/purifier/meb1_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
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
        ui: Ui::Oled(Panel {
            artwork: Artwork::Elite,
            controls: Controls::FourKeys,
        }),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        equipment: Equipment::Controlled(&Controlled {
            drive: motor::drive(board),
            treatment: crate::wire::Treatment {
                plasma: true,
                uv: true,
                ..crate::wire::Treatment::NONE
            },
            settings: SettingsMap::CompactRecords,
            outputs: outputs::OUTPUTS,
        }),
    }
};

/// Runtime projection for the control loop and the host protocol.
pub static CONTROL: crate::wire::Product = PRODUCT.control(Model::Meb1);
