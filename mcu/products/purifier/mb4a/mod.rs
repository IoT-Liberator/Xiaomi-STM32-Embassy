//! Mi Air Purifier 3C. Wiring and clock selection in boards/purifier/mb4a_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
/// Both 3C revisions use the same calibration.
pub mod motor {
    pub use super::super::three_c::SPEEDS;
}
pub mod protocol;
/// Settings and wear records use the selected codec in crates/purifier-storage.
/// See apps/purifier/src/storage for startup reads, tag reconciliation and writes.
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
    inputs: Inputs::Pair(KeyLayout::ModeWithLock),
    ui: Ui::Segmented {
        brightness_max: purifier_core::EXTENDED_BRIGHTNESS_MAX,
    },
    motor: &motor::SPEEDS,
    protocol: Protocol::Numeric(numeric::Session::Factory(&protocol::PROFILE)),
    drive: crate::motor::Drive::Pulse(crate::motor::PulseDrive {
        limits: &crate::motor::MB4_LIMITS,
        pulses_per_rev: 15,
        open: crate::motor::OpeningPolicy::StopOnEdge,
        restart: crate::motor::RestartPolicy::ConfirmationOrPower,
    }),
    treatment: crate::wire::Treatment::NONE,
    outputs: crate::outputs::OutputProfile::CHIRP_ONLY,
    sht4x_conversion: crate::sensors::Sht4xConversion::WholePercent,
    filter_lifetime: purifier_core::filter::Lifetime::nearest_from_minutes(3500),
    storage: Storage::Sparse(super::three_c::STORAGE),
};
