//! Nominal motor speeds in RPM and corresponding airflow in m³/h, where known.
use purifier_core::profile::SpeedProfile;
/// Factory speed and airflow tables of the Xiaomi Smart Air Purifier 4 Pro.
pub static SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &[
        490, 600, 860, 900, 1050, 1200, 1280, 1360, 1440, 1520, 1580, 1650,
    ],
    cadr: Some(&[143, 184, 260, 281, 322, 367, 394, 414, 438, 455, 475, 500]),
    manual_rpm: Some([860, 1050, 1360]),
    sleep_rpm: 490,
    auto_rpm: [490, 860, 900, 1050, 1360, 1650],
    per_unit_calibration: false,
};

use crate::motor::{Drive, OpeningPolicy, Period, RestartPolicy, Tick, TimedDrive};

/// Command waveform, feedback and interlock contract.
pub const DRIVE: Drive = Drive::Timer(TimedDrive {
    period: Period::WholeHz { nominal_hz: 125_000, tick: Tick::ExtraClock },
    minimum_start_ms: 500,
    pulses_per_rev: 15,
    open: OpeningPolicy::StopOnEdge,
    restart: RestartPolicy::ConfirmationOrPower,
});
