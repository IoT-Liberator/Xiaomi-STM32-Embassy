//! Xiaomi Smart Air Purifier 4 Pro. Wiring and clock selection in boards/purifier/ac_m15_sc_b01.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
/// Complete product declaration for the Xiaomi Smart Air Purifier 4 Pro.
pub const PRODUCT: Product = {
    let board = &crate::boards::AC_M15_SC_B01;
    Product {
        identity: Identity {
            id: "vb4",
            name: "Xiaomi Smart Air Purifier 4 Pro",
            model_number: Evidence::Confirmed("AC-M15-SC"),
        },
        board,
        loader: &crate::boot::PAGE_MARK_32K,
        execution: Execution::AsyncTasks,
        ui: Ui::Oled(Panel {
            artwork: Artwork::FourPro,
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
pub static CONTROL: crate::wire::Product = PRODUCT.control(Model::Vb4);
