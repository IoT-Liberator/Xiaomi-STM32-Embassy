//! Synthetic motor limits and a speed table for a 3H powered on in Auto mode.
use purifier_core::{Mode, MotorParams, MotorParamsRaw, Settings, SpeedTableRaw};

pub fn motor() -> MotorParams {
    MotorParams::new(MotorParamsRaw {
        min_run_hz: 200,
        max_hz: 3200,
        stall_threshold_hz: 200,
        spinup_grace_ms: 1000,
        stall_window_ms: 1000,
        retry_backoff_ms: 2000,
        max_retries: 2,
        healthy_reset_ms: 10000,
        min_change_interval_ms: 500,
    })
    .unwrap()
}

/// Unvalidated speeds in Hz.
pub fn raw() -> SpeedTableRaw {
    SpeedTableRaw {
        manual_hz: [600, 1000, 1600],
        sleep_hz: 400,
        favorite_hz: [
            400, 542, 685, 828, 971, 1114, 1257, 1400, 1542, 1685, 1828, 1971, 2114, 2257, 2400,
        ],
        auto_hz: [600, 1000, 1600, 2400, 2600, 2800],
        indicator_limits: [35, 75, 115, 155, 195],
    }
}

pub fn settings() -> Settings {
    Settings {
        power: true,
        mode: Mode::Auto,
        fan_level: 1,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: 2,
    }
}
