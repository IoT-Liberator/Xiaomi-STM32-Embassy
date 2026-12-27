//! The curve of Auto and Sleep (`docs/AUTO_CURVE.md`), from the PM2.5 readings to the demand, one
//! file for each step. Here is what more than one of them needs.
use purifier_core::mean::{self, Pm25Mean};
use purifier_core::{Mode, MotorParams, MotorParamsRaw, Settings, SpeedTable, SpeedTableRaw};
use purifier_core::{curve::CurveParams, indicator::MB3_PM25_LIMITS};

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
fn table(y: [u16; 6]) -> SpeedTable {
    let motor = MotorParams::new(MotorParamsRaw {
        min_run_hz: 200,
        max_hz: 3200,
        stall_threshold_hz: 200,
        spinup_grace_ms: 1000,
        stall_window_ms: 1000,
        retry_backoff_ms: 2000,
        max_retries: 2,
        healthy_reset_ms: 10_000,
        min_change_interval_ms: 500,
    })
    .unwrap();
    SpeedTable::new(
        SpeedTableRaw {
            manual_hz: [600, 1000, 1600],
            sleep_hz: y[0],
            favorite_hz: [1000; 15],
            auto_hz: y,
            indicator_limits: MB3_PM25_LIMITS,
        },
        motor,
    )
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
