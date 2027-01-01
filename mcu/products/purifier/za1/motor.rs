//! Nominal motor speeds in RPM and corresponding airflow in m³/h, where known.
use purifier_core::profile::SpeedProfile;
/// Factory speed and airflow tables of the Smartmi Air Purifier.
pub static SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &[
        420, 640, 850, 960, 1030, 1250, 1360, 1410, 1510, 1560, 1660, 1700, 1850, 1980, 2150,
    ],
    // The original counts 25 m³/h at every speed.
    cadr: Some(&[25; 15]),
    manual_rpm: None,
    sleep_rpm: 420,
    auto_rpm: [420, 640, 1250, 1410, 1700, 2150],
    per_unit_calibration: false,
};

use crate::motor::{Drive, OpeningPolicy, Period, RestartPolicy, Tick, TimedDrive};

/// Command waveform, feedback and interlock contract.
pub const DRIVE: Drive = Drive::Timer(TimedDrive {
    period: Period::WholeHz { nominal_hz: 125_000, tick: Tick::ExtraClock },
    minimum_start_ms: 0,
    pulses_per_rev: 15,
    open: OpeningPolicy::StopOnEdge,
    restart: RestartPolicy::ConfirmationOrPower,
});
