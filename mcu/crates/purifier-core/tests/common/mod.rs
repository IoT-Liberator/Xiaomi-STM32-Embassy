//! Synthetic nominal speed profile and initial settings.
use purifier_core::{Mode, Settings, profile::SpeedProfile};

pub fn profile() -> SpeedProfile {
    SpeedProfile {
        brightness_max: 2,
        favorite_rpm: &[
            400, 542, 685, 828, 971, 1114, 1257, 1400, 1542, 1685, 1828, 1971, 2114, 2257, 2400,
        ],
        cadr: None,
        manual_rpm: Some([600, 1000, 1600]),
        sleep_rpm: 400,
        auto_rpm: [600, 1000, 1600, 2400, 2600, 2800],
        per_unit_calibration: true,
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
