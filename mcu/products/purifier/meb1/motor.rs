//! Nominal motor speeds in RPM and corresponding airflow in m³/h, where known.
use purifier_core::profile::SpeedProfile;
/// Factory speed and airflow tables of the Xiaomi Smart Air Purifier Elite.
pub static SPEEDS: SpeedProfile = SpeedProfile {
    favorite_rpm: &[
        470, 600, 700, 800, 900, 1000, 1100, 1200, 1300, 1400, 1500, 1550, 1600, 1650, 1700,
    ],
    cadr: None,
    manual_rpm: Some([900, 1150, 1400]),
    sleep_rpm: 470,
    auto_rpm: purifier_core::curve::REFERENCE_AUTO_RPM,
    per_unit_calibration: false,
};

use crate::motor::{Drive, OpeningPolicy, Period, RestartPolicy, TimedDrive};

/// Command waveform, feedback and interlock contract.
pub const DRIVE: Drive = Drive::Timer(TimedDrive {
    period: Period::Direct { counter_hz: 1_000_000 },
    minimum_start_ms: 0,
    pulses_per_rev: 15,
    open: OpeningPolicy::StopOnEdge,
    restart: RestartPolicy::ConfirmationOrPower,
});
