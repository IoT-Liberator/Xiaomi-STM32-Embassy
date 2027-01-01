//! Nominal motor speeds in RPM and corresponding airflow in m³/h, where known.
use purifier_core::profile::SpeedProfile;
/// Factory speed and airflow tables of the Xiaomi Smart Air Purifier 4 Lite.
pub static SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &[
        420, 520, 620, 720, 820, 920, 1016, 1116, 1220, 1316, 1420, 1516, 1620, 1792, 1896,
    ],
    sleep_rpm: 420,
    auto_rpm: [420, 520, 920, 1116, 1516, 1896],
    cadr: None,
    manual_rpm: None,
    per_unit_calibration: false,
};

/// Safe range spans both calibrated endpoints of the indexed speed table.
pub const LIMITS: purifier_core::motor::RpmLimits =
    crate::motor::segment_limits(SPEEDS.sleep_rpm, SPEEDS.auto_rpm[5]);
