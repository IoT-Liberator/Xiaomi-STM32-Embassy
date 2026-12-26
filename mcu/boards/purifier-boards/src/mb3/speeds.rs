//! Translate the 3H reference speeds to its whole-Hz fan clock.
use super::RPM_PER_HZ;
use purifier_profiles::MB3;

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
    purifier_core::MotorParamsRaw {
        min_run_hz: STOCK_SLEEP_HZ,
        max_hz: 550,
        stall_threshold_hz: STOCK_SLEEP_HZ,
        spinup_grace_ms: 5_000,
        stall_window_ms: 2_000,
        retry_backoff_ms: 10_000,
        max_retries: 2,
        healthy_reset_ms: 30_000,
        min_change_interval_ms: 500,
    }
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
pub const STOCK_PM25_BANDS: [u16; 5] = MB3.pm25_limits;
/// Stock Auto fan clock per PM2.5 band 0..=5 (Hz): sleep, level 1, an Auto-only speed, level 2,
/// level 3 and the maximum favorite speed.
pub const STOCK_AUTO_HZ: [u16; purifier_core::AUTO_STEPS] = clock(MB3.auto_rpm);

/// Stock Auto fan clock from 21 to 35 µg/m³, not a setting of the unit (Hz).
pub const STOCK_AUTO_LOW_HZ: u16 = MB3.auto_low_rpm.unwrap() / RPM_PER_HZ;

/// The stock speed table of the reference unit. Stock enters a band above its lower limit, so
/// each step starts one above the previous band's limit. Auto without a PM2.5 reading runs at
/// the sleep speed.
#[must_use]
pub const fn speed_table() -> purifier_core::SpeedTableRaw {
    use purifier_core::{AutoStep, SpeedTableRaw};
    let [b0, b1, b2, b3, b4] = STOCK_PM25_BANDS;
    let [h0, h1, h2, h3, h4, h5] = STOCK_AUTO_HZ;
    SpeedTableRaw {
        manual_hz: STOCK_MANUAL_HZ,
        sleep_hz: STOCK_SLEEP_HZ,
        favorite_hz: STOCK_FAVORITE_HZ,
        auto_steps: [
            AutoStep {
                pm25_at_least: 0,
                hz: h0,
            },
            AutoStep {
                pm25_at_least: b0.saturating_add(1),
                hz: h1,
            },
            AutoStep {
                pm25_at_least: b1.saturating_add(1),
                hz: h2,
            },
            AutoStep {
                pm25_at_least: b2.saturating_add(1),
                hz: h3,
            },
            AutoStep {
                pm25_at_least: b3.saturating_add(1),
                hz: h4,
            },
            AutoStep {
                pm25_at_least: b4.saturating_add(1),
                hz: h5,
            },
        ],
        auto_low_hz: STOCK_AUTO_LOW_HZ,
        auto_no_reading_hz: STOCK_SLEEP_HZ,
    }
}
