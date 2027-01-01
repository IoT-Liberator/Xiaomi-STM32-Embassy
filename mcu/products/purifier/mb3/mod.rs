//! Mi Air Purifier 3H. Wiring and clock selection in boards/purifier/ac_m6_b01.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub(crate) mod outputs;
pub mod protocol;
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
        ui: Ui::Oled(Panel {
            artwork: Artwork::ThreeH,
            controls: Controls::TouchAndRear,
        }),
        motor: &motor::SPEEDS,
        protocol: Protocol::Properties(&protocol::PROFILE),
        equipment: Equipment::Controlled(&Controlled {
            drive: motor::drive(board),
            treatment: crate::wire::Treatment::NONE,
            settings: SettingsMap::FullRecords,
            outputs: outputs::OUTPUTS,
        }),
    }
};

/// Runtime projection for the control loop and the host protocol.
pub static CONTROL: crate::wire::Product = PRODUCT.control(Model::Mb3);
