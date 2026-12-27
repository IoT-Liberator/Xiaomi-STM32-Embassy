//! Xiaomi 3C (mb4a) routing observed with stock MCU application 0012.

use purifier_profiles::segmented;

use super::mb4::MB4;
use super::profile::{BoardProfile, KeyLayout, Pin::Pb};

/// Later 3C. PB13 toggles power, PB14 selects mode and controls the lock.
pub const MB4A: BoardProfile = BoardProfile {
    key_layout: KeyLayout::ModeWithLock,
    protocol: &segmented::MB4A,
    keys: [Pb(13), Pb(14)],
    ..MB4
};
