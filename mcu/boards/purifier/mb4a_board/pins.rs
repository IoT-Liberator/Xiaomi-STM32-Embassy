//! Xiaomi 3C (mb4a) routing observed with stock MCU application 0012.
use crate::boards::segment_pins::{Pin::Pb, SegmentPins};
pub const PINS: SegmentPins = crate::boards::three_c_pins::pins([Pb(13), Pb(14)]);
