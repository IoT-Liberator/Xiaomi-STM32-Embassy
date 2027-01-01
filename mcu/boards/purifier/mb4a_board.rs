//! Mi Air Purifier 3C · mb4a (provisional). See mb4a_board/pins.rs for physical pin assignments.
mod pins;
/// Shared buses and revision-specific key order from pins.rs.
pub const MB4A_BOARD: super::Board = super::three_c::assembly(
    "mb4a",
    "mb4a (provisional)",
    &pins::PINS,
    segment_buses!(pins::PINS),
);
