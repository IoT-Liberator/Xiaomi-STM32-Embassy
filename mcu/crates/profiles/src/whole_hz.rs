//! Translate the 3H reference speeds to its whole-Hz fan clock.
use crate::MB3;
const RPM_PER_HZ: u16 = purifier_core::profile::Rpm::RPM_PER_HZ;

const fn clock<const N: usize>(rpm: [u16; N]) -> [u16; N] {
    let mut hz = [0; N];
    let mut i = 0;
    while i < N {
        hz[i] = rpm[i] / RPM_PER_HZ;
        i += 1;
    }
    hz
}

/// Motor parameters, derived from stock behaviour: the fan clock is a quarter of the speed in
/// rpm. The lowest stock speed (Sleep, 390 rpm) is the minimum and the stall threshold, so a
/// missing tach stops the motor at every speed; the maximum is the stock EEPROM limit of
/// 2200 rpm. Start-up grace and stall window are wide because the motor's spin-up time is
/// unknown. A stall stops the motor, retries twice and then latches until the fan is restarted
/// from the fault screen.
#[must_use]
pub const fn motor_params() -> purifier_core::MotorParamsRaw {
    purifier_core::MotorParamsRaw::for_clock(STOCK_SLEEP_HZ, 550)
}

/// Validate the same clock limits for reference and EEPROM speed tables.
#[must_use]
pub fn validated_motor() -> Option<purifier_core::MotorParams> {
    purifier_core::MotorParams::new(motor_params()).ok()
}

/// Fan clock frequencies of the stock firmware (TIM5 output, Hz), per favorite level 0..=14.
/// The fan clock is a quarter of the motor speed in rpm. Sleep, manual and maximum favorite
/// speeds are per-unit settings kept in the EEPROM (300..=2200 rpm); these are the values of the
/// reference unit.
pub const STOCK_FAVORITE_HZ: [u16; purifier_core::FAVORITE_LEVELS] = {
    let mut hz = [0; purifier_core::FAVORITE_LEVELS];
    let mut i = 0;
    while i < hz.len() {
        let rpm = MB3.favorite_rpm[i];
        assert!(rpm <= u16::MAX as u32);
        hz[i] = rpm as u16 / RPM_PER_HZ;
        i += 1;
    }
    hz
};
/// Stock fan clock for manual levels 1, 2 and 3 (Hz).
pub const STOCK_MANUAL_HZ: [u16; 3] = clock(MB3.manual_rpm.unwrap());
/// Stock fan clock in Sleep mode, and in Auto while the air is clean (Hz).
pub const STOCK_SLEEP_HZ: u16 = MB3.sleep_rpm / RPM_PER_HZ;
/// Stock PM2.5 band limits (µg/m³, upper bound inclusive): bands 0..=5. The second limit is a
/// per-unit EEPROM setting (36..=114). Bands 0-1, 2-3 and 4-5 light the three AQI LEDs.
pub const STOCK_PM25_BANDS: [u16; 5] = purifier_core::indicator::MB3_PM25_LIMITS;
/// Stock Auto fan clock per PM2.5 band 0..=5 (Hz): sleep, level 1, an Auto-only speed, level 2,
/// level 3 and the maximum favorite speed.
pub const STOCK_AUTO_HZ: [u16; purifier_core::AUTO_STEPS] = clock(MB3.auto_rpm);

/// The reference unit's clock calibration and independent indicator thresholds.
#[must_use]
pub const fn speed_table() -> purifier_core::SpeedTableRaw {
    purifier_core::SpeedTableRaw {
        manual_hz: STOCK_MANUAL_HZ,
        sleep_hz: STOCK_SLEEP_HZ,
        favorite_hz: STOCK_FAVORITE_HZ,
        auto_hz: STOCK_AUTO_HZ,
        indicator_limits: STOCK_PM25_BANDS,
    }
}
