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

use crate::motor::{COUNTER_HZ, Edge, MotorProfile, MotorRail, OpeningPolicy, RestartPolicy};
use purifier_core::fan::RpmTimer;
/// Preserve half-Hz setpoints with an active-low pulse train.
pub const fn drive(board: &crate::Board) -> MotorProfile {
    MotorProfile {
        limits: None,
        minimum_start_ms: 0,
        rail: MotorRail::FollowsDrive,
        open: OpeningPolicy::StopOnEdge,
        restart: RestartPolicy::ConfirmationOrPower,
        codec: RpmTimer::Direct16 {
            psc: board.clocks.prescaler(COUNTER_HZ),
            counter_hz: COUNTER_HZ,
        },
        active_low: true,
        tach: Edge::Falling,
        pulses_per_rev: 15,
    }
}
