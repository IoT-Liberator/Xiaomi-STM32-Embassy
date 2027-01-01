//! Xiaomi Smart Air Purifier 4 Lite. Wiring and clock selection in boards/purifier/rmb1_board.rs.
//! See mcu/loaders/purifier.rs for the native transfer and memory regions.
use super::*;
use crate::storage::{FilterRecord, PreferenceMap, SparseLayout};
pub mod motor;
pub mod protocol;
/// Settings and wear records use the selected codec in crates/purifier-storage.
/// See apps/purifier/src/storage for startup reads, tag reconciliation and writes.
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
    inputs: Inputs::Pair(KeyLayout::ModeWithWake),
    ui: Ui::Segmented {
        brightness_max: purifier_core::BRIGHTNESS_MAX,
    },
    motor: &motor::SPEEDS,
    protocol: Protocol::Numeric(numeric::Session::Factory(&protocol::PROFILE)),
    drive: crate::motor::Drive::Pulse(crate::motor::PulseDrive {
        limits: &crate::motor::RMB1_LIMITS,
        pulses_per_rev: 15,
        open: crate::motor::OpeningPolicy::StopOnEdge,
        restart: crate::motor::RestartPolicy::ConfirmationOrPower,
    }),
    treatment: crate::wire::Treatment::NONE,
    outputs: crate::outputs::OutputProfile::CHIRP_ONLY,
    sht4x_conversion: crate::sensors::Sht4xConversion::WholePercent,
    filter_lifetime: purifier_core::filter::Lifetime::floor_remaining(
        crate::numeric::INDEXED_FILTER_DAYS * 24,
    ),
    storage: Storage::Sparse(SparseLayout {
        preferences: PreferenceMap::ByteCells,
        filter: FilterRecord::Seconds,
    }),
};
