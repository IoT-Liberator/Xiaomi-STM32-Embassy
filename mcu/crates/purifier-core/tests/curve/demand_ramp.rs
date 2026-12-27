//! Which rule gives the demand (`docs/AUTO_CURVE.md`, section 4), its dead band and its ramp.
use super::{Y, params};
use purifier_core::curve::{CurveParams, CurveSet, STOCK_X};
use purifier_core::demand_ramp::{Active, Inputs, Layer, Row};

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
        stepped: 1_600,
        floor: 0,
    }
}

/// Run ticks of 100 ms from `start` for `ms`; returns the last output and the time.
fn run(
    layer: &mut Layer,
    base: Inputs,
    start: u64,
    ms: u64,
) -> (purifier_core::demand_ramp::Output, u64) {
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
fn a_fault_power_off_and_an_update_stop_at_once_and_restart_the_ramp() {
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
fn without_a_mean_auto_runs_the_capped_no_reading_speed_and_sleep_the_lowest() {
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
fn manual_and_an_inactive_curve_keep_the_speed_of_the_table() {
    let mut layer = Layer::new();
    let manual = Inputs {
        set: None,
        ..inputs(0, Some(500))
    };
    assert_eq!(Layer::row(&manual), Row::Manual);
    assert_eq!(layer.step(&manual).demand, 1_600);
    let stepped = Inputs {
        active: None,
        ..inputs(0, Some(500))
    };
    assert_eq!(Layer::row(&stepped), Row::Stepped);
    let out = layer.step(&stepped);
    assert_eq!((out.demand, out.curve_target, out.ramp_cmd), (1_600, 0, 0));
}

#[test]
fn a_curve_entered_from_manual_starts_at_the_manual_speed() {
    let mut layer = Layer::new();
    let manual = Inputs {
        set: None,
        stepped: 1_000,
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
        stepped: 3_000,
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
fn a_very_narrow_curve_still_moves_by_one_unit() {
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
fn the_dead_band_holds_small_moves_of_the_target() {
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

/// Down to the lowest speed while there is no mean, then up once there is one.
#[test]
fn the_ramp_rises_again_after_a_descent() {
    let mut layer = Layer::new();
    layer.step(&Inputs {
        active: None,
        stepped: 1_600,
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
