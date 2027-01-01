//! Mi Air Purifier 3C · mb4a (provisional). See three_c.rs for the shared electrical schematic.
use crate::boards::segment_pins::{Pin::Pb, SegmentPins};
const PINS: SegmentPins = super::three_c::pins([Pb(13), Pb(14)]);

/// Shared buses and revision-specific key order.
pub const MB4A_BOARD: super::Board =
    super::three_c::assembly("mb4a", "mb4a (provisional)", &PINS, segment_buses!(PINS));
