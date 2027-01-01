//! Mi Air Purifier 3C · mb4 (provisional). See mb4_board/pins.rs for physical pin assignments.
mod pins;
/// Shared buses and revision-specific key order from pins.rs.
pub const MB4_BOARD: super::Board = super::three_c::assembly(
    "mb4",
    "mb4 (provisional)",
    &pins::PINS,
    segment_buses!(pins::PINS),
);
