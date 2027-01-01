//! Mi Air Purifier 3C. Wiring and clock selection in boards/purifier/mb4a_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
/// Both 3C revisions use the same calibration.
pub mod motor {
    pub use super::super::three_c::SPEEDS;
}
pub mod protocol;
/// Complete product declaration for the Mi Air Purifier 3C.
pub const PRODUCT: Product = Product {
    identity: Identity {
        id: "mb4a",
        name: "Mi Air Purifier 3C",
        model_number: Evidence::Unknown,
    },
    board: &crate::boards::MB4A_BOARD,
    loader: &crate::boot::OBSERVED_APPLICATION_ONLY,
    execution: Execution::Cooperative,
    ui: Ui::Segmented {
        keys: KeyLayout::ModeWithLock,
        brightness_max: purifier_core::EXTENDED_BRIGHTNESS_MAX,
    },
    motor: &motor::SPEEDS,
    protocol: Protocol::Numeric(&protocol::PROFILE),
    equipment: Equipment::Pulse {
        limits: &crate::motor::MB4_LIMITS,
        storage: super::three_c::STORAGE,
    },
};
