//! Nominal motor speeds in RPM and corresponding airflow in m³/h, where known.
use purifier_core::profile::SpeedProfile;
/// Favorite speeds of the 3H in nominal RPM.
pub const FAVORITE_RPM: [u32; 15] = [
    390, 660, 770, 1200, 1250, 1300, 1360, 1410, 1510, 1560, 1600, 1700, 1900, 1980, 2150,
];
/// Clean air of the 3H in m³/h at these speeds.
pub const CADR: [u32; 15] = [
    36, 49, 108, 185, 204, 209, 230, 251, 268, 282, 288, 319, 336, 376, 405,
];

/// Factory speed and airflow tables of the Mi Air Purifier 3H.
/// For per-unit overrides follow apps/purifier/src/storage/settings/calibration.rs
/// to products/purifier/calibration.rs and crates/purifier-core/src/profile.rs.
/// The selected FullRecords layout maps the calibration words in
/// crates/purifier-storage/src/layout/full_records.rs.
pub static SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &FAVORITE_RPM,
    cadr: Some(&CADR),
    manual_rpm: Some([770, 1600, 1900]),
    sleep_rpm: 390,
    auto_rpm: [390, 770, 1300, 1600, 1900, 2150],
    per_unit_calibration: true,
};

use crate::motor::{Drive, OpeningPolicy, PulseDrive, RestartPolicy};
use purifier_core::{motor::RpmLimits, profile::Rpm};
/// 3H drive envelope. Preserve stall monitoring from the lowest applied
/// speed (97 Hz, 388 RPM) and the existing 2200 RPM maximum.
pub const LIMITS: RpmLimits = RpmLimits::for_range(Rpm::new(388).unwrap(), Rpm::new(2200).unwrap());

/// The motor accepts a whole-Hz waveform. Convert only at the timer boundary.
pub const DRIVE: Drive = Drive::Pulse(PulseDrive {
    limits: &LIMITS,
    open: OpeningPolicy::ConfirmRunning { after_ms: 250 },
    restart: RestartPolicy::Confirmation,
    pulses_per_rev: 15,
});
