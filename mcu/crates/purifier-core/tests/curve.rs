//! Acceptance tests of the curve specification §9 (STM32 part) on the pure pieces: the mean,
//! the curve, when it runs, the precedence layer with its dead band and ramp, the LED and bar
//! bands, the mode generation and the curve commands.
use purifier_core::curve::{self, CurveParams, CurveSet, STOCK_X};
use purifier_core::indicator::{BAR_THRESHOLDS, Bands, LED_THRESHOLDS, indicator_input};
use purifier_core::layer::{Active, Inputs, Layer, Row};
use purifier_core::mean::{self, Pm25Mean};
use purifier_core::{
    AutoStep, CAUSE_CONTEXT, CAUSE_INTENT, Controller, CurveReject, Mode, MotorParams,
    MotorParamsRaw, Request, RpmMeter, Settings, SpeedTable, SpeedTableRaw,
};

// ---------------------------------------------------------------------------------------------
// §2 mean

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

#[test]
fn an_entry_needs_a_reading_younger_than_three_seconds() {
    let mut m = Pm25Mean::new();
    m.reading(0, 50);
    m.tick(2_999);
    assert_eq!(m.valid_entries(), 1);
    m.tick(3_000);
    assert_eq!(m.valid_entries(), 1, "a 3000 ms old reading is a gap");
}

#[test]
fn the_mean_needs_thirty_entries_and_a_live_sensor() {
    let (m, now) = filled(40, 29);
    assert_eq!(m.mean_x10(now - 1_000), None, "29 entries");
    let (mut m, now) = filled(40, 30);
    let last = now - mean::TICK_MS;
    assert_eq!(m.mean_x10(last + 4_999), Some(400));
    assert_eq!(
        m.mean_x10(last + 5_000),
        None,
        "latest valid reading 5000 ms old"
    );
    // A new reading brings it back at once.
    m.reading(last + 5_000, 40);
    assert_eq!(m.mean_x10(last + 5_000), Some(400));
}

#[test]
fn a_reading_above_1000_counts_as_1000() {
    let mut m = Pm25Mean::new();
    let mut now = 0;
    for _ in 0..mean::MIN_VALID {
        m.reading(now, 2_300);
        m.tick(now);
        now += mean::TICK_MS;
    }
    assert_eq!(m.valid_entries(), mean::MIN_VALID);
    assert!(m.sensor_alive(now));
    assert_eq!(m.current(now), Some(mean::VALID_MAX));
    assert_eq!(m.mean_x10(now), Some(mean::VALID_MAX * 10));
}

#[test]
fn the_ring_wraps_after_sixty_entries() {
    let (mut m, mut now) = filled(100, 60);
    assert_eq!(m.mean_x10(now - 1_000), Some(1_000));
    for _ in 0..60 {
        m.reading(now, 10);
        m.tick(now);
        now += mean::TICK_MS;
    }
    assert_eq!(m.valid_entries(), 60);
    assert_eq!(m.mean_x10(now - 1_000), Some(100));
}

#[test]
fn the_largest_sum_and_rounding_by_tenths() {
    let (m, now) = filled(1_000, 60);
    assert_eq!(m.mean_x10(now - 1_000), Some(10_000));
    // 30 × 10 + 1 × 11 = 311 over 31 → 100.32… → 100 tenths after rounding (1003.2 → 1003).
    let (mut m, now) = filled(10, 30);
    m.reading(now, 11);
    m.tick(now);
    // (311 × 10 + 15) / 31 = 100.8 → 100
    assert_eq!(m.mean_x10(now), Some(100));
    // Half up: values 1 and 2 → 1.5 → 15 tenths.
    let mut m = Pm25Mean::new();
    for (i, v) in [1u16, 2].iter().cycle().take(30).enumerate() {
        let t = i as u64 * 1_000;
        m.reading(t, *v);
        m.tick(t);
    }
    assert_eq!(m.mean_x10(29_000), Some(15));
}

// ---------------------------------------------------------------------------------------------
// §3.1–§3.4 curve

/// Measured stock speeds, used as command units in these tests.
const Y: [u16; 6] = [390, 770, 1300, 1600, 1900, 2150];

fn reference(xs: [i16; 6], ys: [u16; 6], params: CurveParams, pm: f64) -> f64 {
    let gamma = f64::from(params.gamma_x100) / 100.0;
    let mut value = f64::from(ys[5]);
    for seg in 0..5 {
        let (lo, hi) = (f64::from(xs[seg]), f64::from(xs[seg + 1]));
        if pm >= lo && pm < hi {
            let frac = (pm - lo) / (hi - lo);
            let rise = f64::from(ys[seg + 1]) - f64::from(ys[seg]);
            value = f64::from(ys[seg]) + rise * frac.powf(gamma);
            break;
        }
    }
    value.min(f64::from(ys[usize::from(params.cap)]))
}

fn params(gamma_x100: u16, offset: i8, cap: u8) -> CurveParams {
    CurveParams {
        gamma_x100,
        offset,
        cap,
    }
}

#[test]
fn the_curve_passes_the_anchors_for_every_gamma() {
    for g in [60, 100, 200] {
        let p = params(g, 0, 5);
        let x = p.shifted(STOCK_X).unwrap();
        for i in 0..6 {
            let pm = u16::try_from(x[i]).unwrap() * 10;
            assert_eq!(curve::command(x, Y, p, pm), Y[i], "gamma {g} anchor {i}");
        }
    }
}

#[test]
fn the_curve_follows_the_f64_reference_within_one_unit_and_never_falls() {
    for g in [60, 75, 100, 137, 160, 200] {
        for offset in [-20, -5, 0, 15, 40] {
            for cap in 0..=5 {
                let p = params(g, offset, cap);
                let Some(x) = p.shifted(STOCK_X) else {
                    continue;
                };
                let mut last = 0;
                for pm in (0..=3_000).step_by(3) {
                    let got = curve::command(x, Y, p, pm);
                    let want = reference(x, Y, p, f64::from(pm) / 10.0);
                    assert!(
                        (f64::from(got) - want).abs() <= 1.0,
                        "g {g} o {offset} cap {cap} pm {pm}: {got} vs {want}"
                    );
                    assert!(got >= last, "falls at {pm}");
                    last = got;
                }
            }
        }
    }
}

#[test]
fn the_illustrative_values_at_10_and_55() {
    for (g, at10, at55) in [(100, 499, 1035), (160, 441, 945), (60, 569, 1120)] {
        let p = params(g, 0, 5);
        let x = p.shifted(STOCK_X).unwrap();
        assert!(curve::command(x, Y, p, 100).abs_diff(at10) <= 1, "g {g}");
        assert!(curve::command(x, Y, p, 550).abs_diff(at55) <= 1, "g {g}");
    }
}

#[test]
fn the_cap_flattens_the_curve() {
    let p = params(100, 0, 2);
    let x = p.shifted(STOCK_X).unwrap();
    assert_eq!(curve::command(x, Y, p, 2_000), 1_300);
    assert_eq!(curve::command(x, Y, p, 750), 1_300);
    let sleep = CurveParams::SLEEP_DEFAULT;
    let x = sleep.shifted(STOCK_X).unwrap();
    for pm in [0, 100, 5_000, 10_000] {
        assert_eq!(curve::command(x, Y, sleep, pm), 390);
    }
}

#[test]
fn offsets_at_their_limits_and_segments_narrower_than_one() {
    assert!(params(100, -20, 5).shifted(STOCK_X).is_some());
    assert!(params(100, 40, 5).shifted(STOCK_X).is_some());
    assert!(params(100, -21, 5).shifted(STOCK_X).is_none());
    assert!(params(100, 41, 5).shifted(STOCK_X).is_none());
    // An offset that takes anchor 1 below 10 stops there, whatever the first limit of the board.
    let four = [0, 20, 35, 55, 100, 150];
    for offset in [-20, -11, -10] {
        let x = params(100, offset, 5).shifted(four).unwrap();
        assert_eq!(x, [0, 10, 25, 45, 90, 140], "{offset}");
    }
    assert_eq!(params(100, -20, 5).shifted(STOCK_X).unwrap()[1], 15);
    // With x₂ = 36 and offset 0 the segment is 1 wide.
    let x2_36 = curve::anchor_x(Some(36));
    assert_eq!(x2_36[2], 36);
    assert!(params(100, 0, 5).shifted(x2_36).is_some());
    let x2_114 = curve::anchor_x(Some(114));
    assert!(params(100, 0, 5).shifted(x2_114).is_some());
    assert!(params(59, 0, 5).shifted(STOCK_X).is_none());
    assert!(params(201, 0, 5).shifted(STOCK_X).is_none());
    assert!(params(100, 0, 6).shifted(STOCK_X).is_none());
}

#[test]
fn anchor_two_comes_from_the_eeprom_unchanged_and_the_curve_hits_it() {
    assert_eq!(curve::anchor_x(Some(35))[2], 75);
    assert_eq!(curve::anchor_x(Some(115))[2], 75);
    assert_eq!(curve::anchor_x(None)[2], 75);
    for x2 in [36u16, 114] {
        let p = params(100, 0, 5);
        let x = p.shifted(curve::anchor_x(Some(u32::from(x2)))).unwrap();
        assert_eq!(curve::command(x, Y, p, x2 * 10), Y[2], "x2 {x2}");
    }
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
    let mut from = 0;
    SpeedTable::new(
        SpeedTableRaw {
            manual_hz: [600, 1000, 1600],
            sleep_hz: y[0],
            favorite_hz: [1000; 15],
            auto_steps: core::array::from_fn(|i| {
                let step = AutoStep {
                    pm25_at_least: from,
                    hz: y[i],
                };
                from = STOCK_X.get(i + 1).map_or(0, |x| x + 1);
                step
            }),
            auto_hysteresis: 0,
            auto_low_hz: None,
            auto_no_reading_hz: y[0],
        },
        motor,
    )
    .unwrap()
}

#[test]
fn the_anchors_are_the_auto_steps_and_the_curve_waits_for_its_parameters() {
    let mut ctl = Controller::new(settings(true, Mode::Auto), None);
    assert_eq!((ctl.anchor_y(), ctl.curve_ready()), (None, false));
    assert_eq!(
        ctl.set_curve(CurveSet::Auto, 1, params(100, 0, 5)),
        Err(CurveReject::Unsupported)
    );
    ctl.set_table(Some(table(Y)));
    assert_eq!((ctl.anchor_x(), ctl.anchor_y()), (STOCK_X, Some(Y)));
    assert_eq!((ctl.curve_ready(), ctl.curve_active()), (true, false));
    ctl.set_curve(CurveSet::Sleep, 1, params(100, 0, 1))
        .unwrap();
    assert!(ctl.curve_active());
}

// ---------------------------------------------------------------------------------------------
// §3.6 precedence, dead band, ramp

fn active(y: [u16; 6]) -> Active {
    Active {
        x: STOCK_X,
        y,
        auto_no_reading: 1_000,
    }
}

fn inputs(now_ms: u64, mean_x10: Option<u16>) -> Inputs {
    Inputs {
        now_ms,
        inhibit: false,
        off: false,
        update_hold: false,
        set: Some(CurveSet::Auto),
        params: CurveParams::AUTO_DEFAULT,
        active: Some(active(Y)),
        mean_x10,
        legacy: 1_600,
        floor: 0,
    }
}

/// Run ticks of 100 ms from `start` for `ms`; returns the last output and the time.
fn run(
    layer: &mut Layer,
    base: Inputs,
    start: u64,
    ms: u64,
) -> (purifier_core::layer::Output, u64) {
    let mut out = layer.step(&Inputs {
        now_ms: start,
        ..base
    });
    let mut now = start;
    while now < start + ms {
        now += 100;
        out = layer.step(&Inputs {
            now_ms: now,
            ..base
        });
    }
    (out, now)
}

#[test]
fn rows_one_to_three_stop_at_once_and_restart_the_ramp_from_y0() {
    let mut layer = Layer::new();
    let (out, now) = run(&mut layer, inputs(0, Some(2_500)), 0, 40_000);
    assert_eq!(out.demand, 2_150);
    for stop in [
        Inputs {
            inhibit: true,
            ..inputs(now, Some(2_500))
        },
        Inputs {
            off: true,
            ..inputs(now, Some(2_500))
        },
        Inputs {
            update_hold: true,
            ..inputs(now, Some(2_500))
        },
    ] {
        let mut l = layer.clone();
        let out = l.step(&stop);
        assert_eq!(out.demand, 0, "{:?}", Layer::row(&stop));
        assert_eq!((out.curve_target, out.ramp_cmd), (0, 0));
        // Back in the same tick: the ramp starts again at y₀.
        let back = l.step(&inputs(now + 10, Some(2_500)));
        assert_eq!(back.ramp_cmd, 390);
        assert_eq!(back.curve_target, 2_150);
    }
}

#[test]
fn coarse_particles_hold_auto_up_but_not_above_the_cap() {
    for (mean, cap, floor, demand) in [
        (Some(0), 5, 0, 390),
        (Some(0), 5, 1_600, 1_600),
        (Some(0), 2, 1_600, 1_300),
        (Some(2_500), 5, 1_600, 2_150),
        (None, 5, 1_600, 1_600),
        (None, 1, 1_600, 770),
    ] {
        let base = Inputs {
            params: params(100, 0, cap),
            floor,
            ..inputs(0, mean)
        };
        let (out, _) = run(&mut Layer::new(), base, 0, 60_000);
        assert_eq!(out.demand, demand, "{mean:?} {cap} {floor}");
    }
}

#[test]
fn a_lost_reading_in_auto_runs_at_the_capped_no_reading_speed_and_in_sleep_at_y0() {
    let mut layer = Layer::new();
    let base = inputs(0, None);
    assert_eq!(Layer::row(&base), Row::AutoNoMean);
    let (out, _) = run(&mut layer, base, 0, 60_000);
    assert_eq!(out.demand, 1_000);
    let capped = Inputs {
        params: params(100, 0, 1),
        ..base
    };
    let (out, _) = run(&mut layer, capped, 60_100, 60_000);
    assert_eq!(out.demand, 770, "min(auto_no_reading, cap)");
    let sleep = Inputs {
        set: Some(CurveSet::Sleep),
        params: CurveParams::SLEEP_DEFAULT,
        ..base
    };
    assert_eq!(Layer::row(&sleep), Row::SleepNoMean);
    let (out, _) = run(&mut layer, sleep, 120_200, 60_000);
    assert_eq!(out.demand, 390);
}

#[test]
fn manual_and_an_inactive_curve_keep_todays_demand() {
    let mut layer = Layer::new();
    let manual = Inputs {
        set: None,
        ..inputs(0, Some(500))
    };
    assert_eq!(Layer::row(&manual), Row::Manual);
    assert_eq!(layer.step(&manual).demand, 1_600);
    let legacy = Inputs {
        active: None,
        ..inputs(0, Some(500))
    };
    assert_eq!(Layer::row(&legacy), Row::Legacy);
    let out = layer.step(&legacy);
    assert_eq!((out.demand, out.curve_target, out.ramp_cmd), (1_600, 0, 0));
}

#[test]
fn entering_from_manual_starts_at_the_published_demand() {
    let mut layer = Layer::new();
    let manual = Inputs {
        set: None,
        legacy: 1_000,
        ..inputs(0, Some(0))
    };
    layer.step(&manual);
    let out = layer.step(&inputs(50, Some(0)));
    assert_eq!(out.ramp_cmd, 1_000, "starts at the manual demand");
    assert_eq!(out.curve_target, 390);
    // Auto → manual → Auto inside one tick: again from the published manual demand.
    layer.step(&Inputs {
        now_ms: 60,
        ..manual
    });
    let out = layer.step(&inputs(70, Some(0)));
    assert_eq!(out.ramp_cmd, 1_000);
    // A manual demand above y₅ is limited to y₅.
    let mut layer = Layer::new();
    layer.step(&Inputs {
        legacy: 3_000,
        ..manual
    });
    assert_eq!(layer.step(&inputs(10, Some(0))).ramp_cmd, 2_150);
}

#[test]
fn the_ramp_never_overshoots_and_takes_the_specified_time() {
    // Span 1760: up by 10 a tick (176 ticks), down by 5 a tick (352 ticks).
    let y = [390, 770, 1300, 1600, 1900, 2150];
    let mut layer = Layer::new();
    let base = Inputs {
        active: Some(active(y)),
        ..inputs(0, Some(2_500))
    };
    layer.step(&base);
    let mut now = 0;
    let mut ticks = 0;
    loop {
        now += 100;
        let out = layer.step(&Inputs {
            now_ms: now,
            ..base
        });
        assert!(out.ramp_cmd <= 2_150);
        ticks += 1;
        if out.ramp_cmd == 2_150 {
            break;
        }
    }
    assert_eq!(ticks, 176);
    let down = Inputs {
        mean_x10: Some(0),
        ..base
    };
    let mut ticks = 0;
    loop {
        now += 100;
        let out = layer.step(&Inputs {
            now_ms: now,
            ..down
        });
        assert!(out.ramp_cmd >= 390);
        ticks += 1;
        if out.ramp_cmd == 390 {
            break;
        }
    }
    assert_eq!(ticks, 352);
}

#[test]
fn spans_zero_and_one_step_by_one_unit() {
    for (y, target) in [([500u16; 6], 500u16), ([500, 500, 500, 500, 500, 501], 501)] {
        let mut layer = Layer::new();
        let base = Inputs {
            active: Some(active(y)),
            ..inputs(0, Some(2_500))
        };
        let (out, _) = run(&mut layer, base, 0, 1_000);
        assert_eq!(out.ramp_cmd, target);
        assert_eq!(out.curve_target, target);
    }
    // Span 50: the dead band is 1 unit, each tick at least 1 unit.
    let y = [500, 510, 520, 530, 540, 550];
    let mut layer = Layer::new();
    let base = Inputs {
        active: Some(active(y)),
        ..inputs(0, Some(2_500))
    };
    layer.step(&base);
    let out = layer.step(&Inputs {
        now_ms: 100,
        ..base
    });
    assert_eq!(out.ramp_cmd, 501);
    let (out, _) = run(&mut layer, base, 200, 10_000);
    assert_eq!(out.ramp_cmd, 550);
}

#[test]
fn the_dead_band_holds_small_moves_inside_one_row() {
    // Span 1760 → dead band 18 units.
    let mut layer = Layer::new();
    let base = inputs(0, Some(100));
    let (out, now) = run(&mut layer, base, 0, 60_000);
    let settled = out.curve_target;
    // A small change of the mean moves the target by less than 18: held.
    let (out, now) = run(
        &mut layer,
        Inputs {
            mean_x10: Some(103),
            ..base
        },
        now + 100,
        2_000,
    );
    assert_eq!(out.curve_target, settled);
    // A larger change passes.
    let (out, _) = run(
        &mut layer,
        Inputs {
            mean_x10: Some(150),
            ..base
        },
        now + 100,
        2_000,
    );
    assert_ne!(out.curve_target, settled);
}

#[test]
fn a_lower_cap_lowers_at_once() {
    let mut layer = Layer::new();
    let (out, now) = run(&mut layer, inputs(0, Some(2_500)), 0, 40_000);
    assert_eq!(out.ramp_cmd, 2_150);
    let out = layer.step(&Inputs {
        params: params(100, 0, 1),
        ..inputs(now + 10, Some(2_500))
    });
    assert_eq!((out.ramp_cmd, out.curve_target), (770, 770));
}

// ---------------------------------------------------------------------------------------------
// §3.7 LED and bar

#[test]
fn bands_rise_at_the_threshold_and_fall_three_below() {
    let mut led = Bands::new(LED_THRESHOLDS);
    assert_eq!(led.update(Some(740)), Some(0));
    assert_eq!(led.update(Some(750)), Some(1));
    assert_eq!(led.update(Some(720)), Some(1), "v = T − 3 stays above");
    assert_eq!(led.update(Some(719)), Some(0));
    assert_eq!(led.update(Some(1_500)), Some(2));
    assert_eq!(led.update(Some(1_471)), Some(2));
    assert_eq!(led.update(Some(1_469)), Some(1));
    let mut bar = Bands::new(BAR_THRESHOLDS);
    assert_eq!(bar.update(Some(350)), Some(1));
    assert_eq!(bar.update(Some(1_600)), Some(3));
    // Silence: no band; the next value sets the band without hysteresis.
    assert_eq!(bar.update(None), None);
    assert_eq!(bar.update(Some(330)), Some(0));
}

#[test]
fn the_indicator_follows_the_reading_while_warming_up_and_nothing_when_silent() {
    let mut m = Pm25Mean::new();
    assert_eq!(indicator_input(&m, 0), None, "before the first reading");
    m.reading(0, 80);
    m.tick(0);
    assert_eq!(
        indicator_input(&m, 0),
        Some(800),
        "warming up: the current reading"
    );
    assert_eq!(indicator_input(&m, 5_000), None, "silent");
    let (m, now) = filled(40, 30);
    assert_eq!(indicator_input(&m, now - 1_000), Some(400), "the mean");
}

// ---------------------------------------------------------------------------------------------
// §3.9 mode generation, §4.2 curve commands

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

fn ctl(power: bool, mode: Mode) -> Controller {
    Controller::new(settings(power, mode), Some(table(Y)))
}

#[test]
fn every_power_or_mode_intent_grows_the_generation() {
    let mut c = ctl(true, Mode::Auto);
    c.apply(Request::SetMode(Mode::Auto)).unwrap();
    assert_eq!(c.mode_gen(), 1, "also without a change");
    c.apply(Request::SetPower(true)).unwrap();
    assert_eq!(c.mode_gen(), 2);
    c.apply(Request::SetBuzzer(false)).unwrap();
    assert_eq!(c.mode_gen(), 2);
    // SetMode while off keeps the mode, stays off and counts.
    c.apply(Request::SetPower(false)).unwrap();
    c.apply(Request::SetMode(Mode::Sleep)).unwrap();
    assert_eq!(c.mode_gen(), 4);
    assert!(!c.settings().power);
    assert_eq!(c.settings().mode, Mode::Sleep);
}

#[test]
fn set_curve_checks_in_order() {
    let mut inactive = Controller::new(settings(true, Mode::Auto), None);
    assert_eq!(
        inactive.set_curve(CurveSet::Auto, 0, CurveParams::AUTO_DEFAULT),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        inactive.set_curve(CurveSet::Auto, 1, params(300, 0, 5)),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        inactive.set_curve(CurveSet::Auto, 1, CurveParams::AUTO_DEFAULT),
        Err(CurveReject::Unsupported)
    );
    let mut c = ctl(true, Mode::Auto);
    assert_eq!(c.set_curve(CurveSet::Sleep, 7, params(160, 5, 1)), Ok(()));
    assert_eq!(c.curve(CurveSet::Sleep).rev, 7);
    assert_eq!(c.curve(CurveSet::Sleep).params, params(160, 5, 1));
    assert_eq!(c.curve(CurveSet::Auto).rev, 0);
}

#[test]
fn set_mode_if_checks_in_order_and_counts_only_a_start() {
    let mut c = ctl(true, Mode::Auto);
    c.set_curve(CurveSet::Sleep, 3, CurveParams::SLEEP_DEFAULT)
        .unwrap();
    let r#gen = c.mode_gen();
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Auto, 3, false),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        c.set_mode_if(Mode::Favorite, r#gen, CurveSet::Auto, 3, false),
        Err(CurveReject::OutOfRange)
    );
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 0, false),
        Err(CurveReject::OutOfRange)
    );
    let mut inactive = Controller::new(settings(true, Mode::Auto), None);
    assert_eq!(
        inactive.set_mode_if(Mode::Sleep, 0, CurveSet::Sleep, 3, false),
        Err(CurveReject::Unsupported)
    );
    assert_eq!(
        c.set_mode_if(
            Mode::Sleep,
            r#gen.wrapping_add(1),
            CurveSet::Sleep,
            3,
            false
        ),
        Err(CurveReject::Stale)
    );
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 4, false),
        Err(CurveReject::Stale)
    );
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 3, true),
        Err(CurveReject::Stale),
        "a start while on"
    );
    // A context switch: the mode changes, the generation does not, the cause is context.
    assert_eq!(
        c.set_mode_if(Mode::Sleep, r#gen, CurveSet::Sleep, 3, false),
        Ok(true)
    );
    assert_eq!(c.mode_gen(), r#gen);
    assert_eq!(c.last_mode_cause(), CAUSE_CONTEXT);
    // Not from favorite, not while off.
    c.apply(Request::SetMode(Mode::Favorite)).unwrap();
    assert_eq!(c.last_mode_cause(), CAUSE_INTENT);
    let r#gen = c.mode_gen();
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 0, false),
        Err(CurveReject::OutOfRange)
    );
    c.set_curve(CurveSet::Auto, 1, CurveParams::AUTO_DEFAULT)
        .unwrap();
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 1, false),
        Err(CurveReject::Stale)
    );
    c.apply(Request::SetPower(false)).unwrap();
    let r#gen = c.mode_gen();
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 1, false),
        Err(CurveReject::Stale)
    );
    // A start from off, in any mode: power on, mode set, one count.
    assert_eq!(
        c.set_mode_if(Mode::Auto, r#gen, CurveSet::Auto, 1, true),
        Ok(true)
    );
    assert_eq!(c.mode_gen(), r#gen.wrapping_add(1));
    assert!(c.settings().power);
    assert_eq!(c.settings().mode, Mode::Auto);
    assert_eq!(c.last_mode_cause(), CAUSE_INTENT);
}

#[test]
fn set_if_gen_checks_and_counts_once() {
    let mut c = Controller::new(settings(false, Mode::Auto), None);
    assert_eq!(c.set_if_gen(0, None, None), Err(CurveReject::OutOfRange));
    assert_eq!(c.set_if_gen(1, Some(true), None), Err(CurveReject::Stale));
    assert_eq!(c.set_if_gen(0, Some(true), Some(Mode::Favorite)), Ok(true));
    assert_eq!(c.mode_gen(), 1);
    assert!(c.settings().power);
    assert_eq!(c.settings().mode, Mode::Favorite);
    // Power off with a mode: the mode is kept for later.
    assert_eq!(c.set_if_gen(1, Some(false), Some(Mode::Sleep)), Ok(true));
    assert_eq!(c.mode_gen(), 2);
    assert_eq!(c.settings().mode, Mode::Sleep);
    assert!(!c.settings().power);
    // The same values again still count.
    assert_eq!(c.set_if_gen(2, Some(false), None), Ok(false));
    assert_eq!(c.mode_gen(), 3);
}

#[test]
fn the_generation_wraps() {
    let mut c = ctl(true, Mode::Auto);
    for _ in 0..=u32::from(u16::MAX) {
        c.apply(Request::SetPower(true)).unwrap();
    }
    assert_eq!(c.mode_gen(), 0);
}

#[test]
fn a_power_dip_is_seen_once() {
    let mut c = ctl(true, Mode::Auto);
    assert!(!c.take_power_dip());
    c.apply(Request::SetPower(false)).unwrap();
    c.apply(Request::SetPower(true)).unwrap();
    assert!(c.take_power_dip(), "off then on between two looks");
    assert!(!c.take_power_dip());
}

// ---------------------------------------------------------------------------------------------
// §3.10 rpm

#[test]
fn rpm_from_one_second_windows() {
    let mut meter = RpmMeter::new(2);
    assert_eq!(meter.add(0, 0), None);
    let mut out = None;
    for t in (100..=1_000).step_by(100) {
        out = meter.add(t, 5);
    }
    // 50 pulses in 1 s at 2 a revolution: 1500 rpm.
    assert_eq!(out, Some(1_500));
}

/// Down to the lowest speed while there is no mean, then up once there is one.
#[test]
fn the_ramp_rises_again_after_a_descent() {
    let mut layer = Layer::new();
    layer.step(&Inputs {
        active: None,
        legacy: 1_600,
        ..inputs(0, None)
    });
    let quiet = Inputs {
        active: Some(Active {
            auto_no_reading: Y[0],
            ..active(Y)
        }),
        ..inputs(0, None)
    };
    let (out, now) = run(&mut layer, quiet, 5, 40_000);
    assert_eq!(out.demand, Y[0]);
    let (out, _) = run(
        &mut layer,
        Inputs {
            mean_x10: Some(600),
            ..quiet
        },
        now + 5,
        40_000,
    );
    assert_eq!(out.demand, out.curve_target);
    assert!(out.demand > Y[0]);
}
