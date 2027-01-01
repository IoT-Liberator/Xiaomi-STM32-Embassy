//! Xiaomi 3C (mb4) routing observed with stock MCU application 0006.
use crate::boards::segment_pins::{Pin::Pb, SegmentPins};
pub const PINS: SegmentPins = crate::boards::three_c_pins::pins([Pb(14), Pb(13)]);
