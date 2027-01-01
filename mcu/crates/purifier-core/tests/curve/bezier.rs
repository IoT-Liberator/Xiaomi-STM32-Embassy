//! Independent real-valued oracle. De Casteljau evaluates five levels of
//! line segments, with no power-basis coefficients from the firmware.
use super::{Y, params};
use purifier_core::curve::{PM25_ANCHORS, REFERENCE_AUTO_RPM, Response};

fn ordinate(mut v: [f64; 6], t: f64) -> f64 {
    for n in (1..=5).rev() {
        for i in 0..n {
            v[i] += (v[i + 1] - v[i]) * t;
        }
    }
    v[0]
}

fn expected(pm: u16, offset: i8, gamma: u16) -> f64 {
    let d = f64::from(offset.max(-10));
    let x = [0., 20. + d, 35. + d, 55. + d, 100. + d, 150. + d];
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..50 {
        let t = f64::midpoint(lo, hi);
        if ordinate(x, t) * 10. < f64::from(pm) {
            lo = t;
        } else {
            hi = t;
        }
    }
    (ordinate([0., 430., 680., 780., 930., 1230.], hi) / 1230.).powf(f64::from(gamma) / 100.)
}

#[test]
fn custom_uses_one_global_exponent_and_the_full_calibrated_range() {
    for exponent in [60, 70, 80, 90, 100, 115, 130, 150, 175, 200] {
        for offset in (-20..=40).step_by(5) {
            let knobs = params(exponent, offset, 5);
            let x = knobs.shifted(PM25_ANCHORS).unwrap();
            let mut last = 0;
            for pm in (0..=2000).step_by(10).chain([1, 349, 351, 1499, u16::MAX]) {
                let fraction = expected(pm, offset, exponent);
                for y in [Y, REFERENCE_AUTO_RPM, [451, 771, 1301, 1507, 1711, 2199]] {
                    let actual = Response::Bezier.rpm(x, y, knobs, pm);
                    let exact = f64::from(y[0]) + fraction * f64::from(y[5] - y[0]);
                    assert!(
                        (exact - f64::from(actual)).abs() <= 0.5002,
                        "{pm} {knobs:?}: {actual} vs {exact}"
                    );
                    if y == Y && pm % 10 == 0 {
                        assert!(actual >= last);
                        last = actual;
                    }
                }
            }
        }
    }
}

#[test]
fn the_interior_points_guide_the_shape_and_caps_apply_after_projection() {
    for (gamma, expected) in [(60, 1245), (100, 1040), (150, 858)] {
        let knobs = params(gamma, 0, 5);
        let x = knobs.shifted(PM25_ANCHORS).unwrap();
        assert_eq!(
            Response::Bezier.rpm(x, REFERENCE_AUTO_RPM, knobs, 350),
            expected
        );
        assert_eq!(
            Response::Anchored.rpm(x, REFERENCE_AUTO_RPM, knobs, 350),
            1150
        );
        let capped = params(gamma, 0, 1);
        assert_eq!(Response::Bezier.rpm(x, Y, capped, 0), 390);
        assert_eq!(Response::Bezier.rpm(x, Y, capped, 1500), 770);
    }
}
