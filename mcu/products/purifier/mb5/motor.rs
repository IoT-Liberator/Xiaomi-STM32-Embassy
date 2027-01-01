//! Nominal motor speeds in RPM and corresponding airflow in m³/h, where known.
use purifier_core::profile::SpeedProfile;
/// Factory speed and airflow tables of the Xiaomi Smart Air Purifier 4.
pub static SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &[
        450, 520, 900, 1050, 1250, 1400, 1450, 1500, 1640, 1700, 1800, 2000,
    ],
    cadr: Some(&[56, 82, 102, 153, 197, 236, 247, 280, 306, 316, 355, 400]),
    manual_rpm: Some([900, 1250, 1500]),
    sleep_rpm: 450,
    auto_rpm: [450, 900, 1050, 1250, 1500, 2000],
    per_unit_calibration: false,
};

use crate::motor::{Drive, OpeningPolicy, Period, RestartPolicy, Tick, TimedDrive};

/// Command waveform, feedback and interlock contract.
pub const DRIVE: Drive = Drive::Timer(TimedDrive {
    period: Period::WholeHz { nominal_hz: 1_000_000, tick: Tick::Nominal },
    minimum_start_ms: 500,
    pulses_per_rev: 15,
    open: OpeningPolicy::StopOnEdge,
    restart: RestartPolicy::ConfirmationOrPower,
});
