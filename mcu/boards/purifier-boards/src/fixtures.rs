//! Named boards for host tests of the register adapter. These fixtures
//! select known products to compare their behavior under the same stimulus.
//! Firmware uses `Numeric::SELECTED_BOARD` and needs no per-product export.
use crate::BoardProfile;
use purifier_profiles::catalogue::{mb4, mb4a, rmb1};

/// Mi Air Purifier 3C.
pub const MB4: BoardProfile = BoardProfile::bind(&mb4::PRODUCT);
/// Second 3C revision.
pub const MB4A: BoardProfile = BoardProfile::bind(&mb4a::PRODUCT);
/// Xiaomi Smart Air Purifier 4 Lite.
pub const RMB1: BoardProfile = BoardProfile::bind(&rmb1::PRODUCT);
