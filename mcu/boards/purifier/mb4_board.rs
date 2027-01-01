//! Mi Air Purifier 3C · mb4 (provisional). See three_c.rs for the shared electrical schematic.
use crate::boards::segment_pins::{Pin::Pb, SegmentPins};
const PINS: SegmentPins = super::three_c::pins([Pb(14), Pb(13)]);

/// Shared buses and revision-specific key order.
pub const MB4_BOARD: super::Board =
    super::three_c::assembly("mb4", "mb4 (provisional)", &PINS, segment_buses!(PINS));
