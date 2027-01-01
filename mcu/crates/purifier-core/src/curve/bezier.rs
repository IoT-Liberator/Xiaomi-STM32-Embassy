//! One planar quintic for the Custom PM2.5 profile. Invert the horizontal
//! coordinate first. Parameter t is not a linear fraction of the PM range.
//! The fixed-point representation avoids software floats on Cortex-M0.
use super::{ANCHORS, REFERENCE_AUTO_RPM, gamma};

// Up to 190 µg/m³ on X and 1230 rpm on Y. A value in Q21 fits in u32.
// The bisection parameter has 28 fractional bits. Even intermediate Horner
// products for the allowed shifts fit in a signed 64-bit accumulator.
const SCALE: u32 = 1 << 21;
const BITS: u32 = 28;
const END: u32 = 1 << BITS;

/// Power-basis coefficients from forward differences of the control points.
/// The origin is zero. Evaluate five products per bisection step.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "The largest control ordinate is 1230."
)]
const fn coefficients([_, p1, p2, p3, p4, p5]: [i32; ANCHORS]) -> [i32; 5] {
    [
        5 * p1,
        10 * (p2 - 2 * p1),
        10 * (p3 - 3 * p2 + 3 * p1),
        5 * (p4 - 4 * p3 + 6 * p2 - 4 * p1),
        p5 - 5 * p4 + 10 * p3 - 10 * p2 + 5 * p1,
    ]
}

#[allow(
    clippy::arithmetic_side_effects,
    reason = "Each partial polynomial is below 8192 in magnitude. Q21 times Q28 fits i64."
)]
fn evaluate(axis: &[i32; 5], t: u32) -> u32 {
    let mut value = 0i64;
    for &coefficient in axis.iter().rev() {
        let term = i64::from(coefficient) * i64::from(SCALE);
        value = ((value + term) * i64::from(t)) >> BITS;
    }
    u32::try_from(value).unwrap_or_default()
}

const Y: [i32; ANCHORS] = {
    let [base, a, b, c, d, e] = REFERENCE_AUTO_RPM;
    [
        0,
        a.saturating_sub(base) as i32,
        b.saturating_sub(base) as i32,
        c.saturating_sub(base) as i32,
        d.saturating_sub(base) as i32,
        e.saturating_sub(base) as i32,
    ]
};
const VERTICAL: [i32; 5] = coefficients(Y);
const HEIGHT: u32 = Y[5].unsigned_abs() * SCALE;

#[allow(
    clippy::arithmetic_side_effects,
    reason = "Interior PM is below 1900 tenths. The bisection interval stays within 0..=2^28."
)]
pub(super) fn response(x: [i16; ANCHORS], pm_x10: u16, exponent: u16) -> u64 {
    if pm_x10 == 0 {
        return 0;
    }
    if i32::from(pm_x10) >= i32::from(x[5]) * 10 {
        return 1 << 31;
    }
    let horizontal = coefficients(x.map(i32::from));
    let target = u32::from(pm_x10) * SCALE;
    let mut low = 0;
    let mut high = END;
    while high - low > 1 {
        let mid = u32::midpoint(low, high);
        if evaluate(&horizontal, mid) * 10 < target {
            low = mid;
        } else {
            high = mid;
        }
    }
    gamma::fraction(evaluate(&VERTICAL, high), HEIGHT, exponent)
}
