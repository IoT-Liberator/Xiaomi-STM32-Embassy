//! Xiaomi Smart Air Purifier 4 Lite. Wiring and clock selection in boards/purifier/rmb1_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
pub mod motor;
pub mod protocol;
/// Complete product declaration for the Xiaomi Smart Air Purifier 4 Lite.
pub const PRODUCT: Product = Product {
    identity: Identity {
        id: "rmb1",
        name: "Xiaomi Smart Air Purifier 4 Lite",
        model_number: Evidence::Inferred("AC-M17-SC"),
    },
    board: &crate::boards::RMB1_BOARD,
    loader: &crate::boot::OBSERVED_APPLICATION_ONLY,
    execution: Execution::Cooperative,
    ui: Ui::Segmented {
        keys: KeyLayout::ModeWithWake,
        brightness_max: purifier_core::BRIGHTNESS_MAX,
    },
    motor: &motor::SPEEDS,
    protocol: Protocol::Numeric(&protocol::PROFILE),
    equipment: Equipment::Pulse {
        limits: &crate::motor::RMB1_LIMITS,
        storage: SparseLayout {
            preferences: PreferenceMap::ByteCells,
            filter: FilterRecord::Seconds,
        },
    },
};
