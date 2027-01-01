//! The curve of Auto and Sleep (`docs/apps/purifier/auto-curve.md`), from the PM2.5 readings to the demand, one
//! file for each step. Here is what more than one of them needs.
use purifier_core::mean::{self, Pm25Mean};
use purifier_core::{
    Mode, Settings,
    curve::CurveParams,
    profile::{SpeedProfile, UnitSpeeds},
};

mod commands;
mod demand_ramp;
mod indicator;
mod mean_of_a_minute;
mod shape;

/// Measured stock speeds, used as command units in these tests.
const Y: [u16; 6] = [390, 770, 1300, 1600, 1900, 2150];

fn params(gamma_x100: u16, offset: i8, cap: u8) -> CurveParams {
    CurveParams {
        gamma_x100,
        offset,
        cap,
    }
}

fn filled(value: u16, entries: usize) -> (Pm25Mean, u64) {
    let mut m = Pm25Mean::new();
    let mut now = 0;
    for _ in 0..entries {
        m.reading(now, value);
        m.tick(now);
        now += mean::TICK_MS;
    }
    (m, now)
}

/// A 3H with these Auto speeds.
fn table(y: [u16; 6]) -> UnitSpeeds {
    SpeedProfile {
        brightness_max: 2,
        favorite_rpm: &[1000; 15],
        cadr: None,
        manual_rpm: Some([600, 1000, 1600]),
        sleep_rpm: y[0],
        auto_rpm: y,
        per_unit_calibration: true,
    }
    .speeds()
    .unwrap()
}

fn settings(power: bool, mode: Mode) -> Settings {
    Settings {
        power,
        mode,
        fan_level: 1,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: 2,
    }
}
