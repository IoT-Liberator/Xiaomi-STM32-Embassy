//! The curve itself: anchors, gamma, offset and cap, against a reference in f64.
use super::{Y, params};
use purifier_core::curve::{self, CurveParams, STOCK_X};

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
fn the_curve_has_the_documented_values_at_10_and_55() {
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
fn parameters_beyond_their_limits_are_refused_and_anchor_1_never_goes_below_10() {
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
fn anchor_2_is_the_stored_threshold_within_36_to_114_and_the_curve_hits_it() {
    assert_eq!(curve::anchor_x(Some(35))[2], 75);
    assert_eq!(curve::anchor_x(Some(115))[2], 75);
    assert_eq!(curve::anchor_x(None)[2], 75);
    for x2 in [36u16, 114] {
        let p = params(100, 0, 5);
        let x = p.shifted(curve::anchor_x(Some(u32::from(x2)))).unwrap();
        assert_eq!(curve::command(x, Y, p, x2 * 10), Y[2], "x2 {x2}");
    }
}
