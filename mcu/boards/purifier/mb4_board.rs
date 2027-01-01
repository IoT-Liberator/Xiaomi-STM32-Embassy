//! Mi Air Purifier 3C · mb4 (provisional). See three_c.rs for the shared electrical schematic.
use crate::boards::segment_pins::{Pin::Pb, SegmentPins};
const PINS: SegmentPins = {
    let power_and_mode = Pb(14);
    let brightness = Pb(13);
    super::three_c::pins([power_and_mode, brightness])
};

/// Shared buses and revision-specific key order.
pub const MB4_BOARD: super::Board =
    super::three_c::assembly("mb4", "mb4 (provisional)", &PINS, segment_buses!(PINS));
