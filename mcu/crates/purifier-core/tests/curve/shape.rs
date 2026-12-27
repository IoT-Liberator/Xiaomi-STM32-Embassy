//! The curve itself: anchors, gamma, offset and cap, against a reference in f64.
use super::{Y, params};
use purifier_core::curve::{self, CurveParams, PM25_ANCHORS};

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

#[test]
fn the_curve_passes_the_anchors_for_every_gamma() {
    for g in [60, 100, 200] {
        let p = params(g, 0, 5);
        let x = p.shifted(PM25_ANCHORS).unwrap();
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
                let Some(x) = p.shifted(PM25_ANCHORS) else {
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
fn the_curve_interpolates_at_10_and_hits_the_anchor_at_55() {
    for (g, at10) in [(100, 580), (160, 515), (60, 641)] {
        let p = params(g, 0, 5);
        let x = p.shifted(PM25_ANCHORS).unwrap();
        assert!(curve::command(x, Y, p, 100).abs_diff(at10) <= 1, "g {g}");
        assert_eq!(curve::command(x, Y, p, 550), 1600, "g {g}");
    }
}

#[test]
fn the_cap_flattens_the_curve() {
    let p = params(100, 0, 2);
    let x = p.shifted(PM25_ANCHORS).unwrap();
    assert_eq!(curve::command(x, Y, p, 2_000), 1_300);
    assert_eq!(curve::command(x, Y, p, 750), 1_300);
    let sleep = CurveParams::SLEEP_DEFAULT;
    let x = sleep.shifted(PM25_ANCHORS).unwrap();
    for pm in [0, 100, 5_000, 10_000] {
        assert_eq!(curve::command(x, Y, sleep, pm), 390);
    }
}

#[test]
fn parameters_beyond_their_limits_are_refused_and_anchor_1_never_goes_below_10() {
    assert!(params(100, -20, 5).shifted(PM25_ANCHORS).is_some());
    assert!(params(100, 40, 5).shifted(PM25_ANCHORS).is_some());
    assert!(params(100, -21, 5).shifted(PM25_ANCHORS).is_none());
    assert!(params(100, 41, 5).shifted(PM25_ANCHORS).is_none());
    for offset in [-20, -11, -10] {
        let x = params(100, offset, 5).shifted(PM25_ANCHORS).unwrap();
        assert_eq!(x, [0, 10, 25, 45, 90, 140], "{offset}");
    }
    assert!(params(59, 0, 5).shifted(PM25_ANCHORS).is_none());
    assert!(params(201, 0, 5).shifted(PM25_ANCHORS).is_none());
    assert!(params(100, 0, 6).shifted(PM25_ANCHORS).is_none());
}

#[test]
fn integer_linear_curve_rounds_half_up_and_obeys_the_cap_at_boundaries() {
    let p = CurveParams::AUTO_DEFAULT;
    let x = p.shifted(PM25_ANCHORS).unwrap();
    let y = [100, 101, 200, 201, 202, 203];
    for (pm, expect) in [
        (0, 100),
        (99, 100),
        (100, 101),
        (199, 101),
        (200, 101),
        (350, 200),
        (1500, 203),
    ] {
        assert_eq!(curve::command(x, y, p, pm), expect, "pm={pm}");
    }
    let capped = params(100, 0, 1);
    for pm in [100, 200, 201, 350, 1500, u16::MAX] {
        assert_eq!(curve::command(x, y, capped, pm), 101);
    }
    // A wide, valid segment can place the two factors close to the u16 maximum.
    let wide = [0, 6_554, 8_000, 10_000, 12_000, 14_000];
    let tall = [1, u16::MAX, u16::MAX, u16::MAX, u16::MAX, u16::MAX];
    let want = reference(wide, tall, p, f64::from(u16::MAX) / 10.0).round();
    assert!((f64::from(curve::command(wide, tall, p, u16::MAX)) - want).abs() < f64::EPSILON);
}
