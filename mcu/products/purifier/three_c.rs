//! Shared 3C motor and storage contracts for both key assemblies.
use crate::storage::{FilterRecord, PreferenceMap, SparseLayout};
use purifier_core::profile::SpeedProfile;

/// Settings and filter minutes use independent records with CRCs.
pub const STORAGE: SparseLayout = SparseLayout {
    preferences: PreferenceMap::CrcRecords,
    filter: FilterRecord::MinutesWithCrc,
};

/// Direct Favorite RPM with a reset value of 2000.
pub const SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &[2000],
    cadr: None,
    manual_rpm: None,
    sleep_rpm: 388,
    auto_rpm: [388, 848, 1248, 1600, 1700, 2000],
    per_unit_calibration: false,
};
