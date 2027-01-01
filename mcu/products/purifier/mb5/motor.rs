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

use crate::motor::{COUNTER_HZ, MotorProfile, MotorRail, truncated_drive};
use purifier_core::fan::RpmTimer;
/// 4 uses a true 1 MHz counter.
pub const fn drive(board: &crate::Board) -> MotorProfile {
    MotorProfile {
        minimum_start_ms: 500,
        rail: MotorRail::HoldUntilGrilleOpens,
        ..truncated_drive(RpmTimer::Truncated16 {
            psc: board.clocks.prescaler(COUNTER_HZ),
            numerator: COUNTER_HZ,
        })
    }
}
