//! Fractional powers for the six-anchor fan curve, without software floating
//! point on Cortex-M0. The ordinary linear curve uses exact integer division.
//!
//! The position is in [0, 1). Compute log2 by repeated squaring, multiply by
//! gamma, then recover the fraction using the binary digits of the exponent.
//! Q31 keeps even the smallest supported interval well above one count.
const ONE: u64 = 1 << 31;
const BITS: u32 = 26;

// round(2^31 * 2^(-1 / 2^i)), for i = 1..=BITS.
const FACTORS: [u32; BITS as usize] = [
    1_518_500_250,
    1_805_811_301,
    1_969_251_188,
    2_056_437_387,
    2_101_467_502,
    2_124_350_982,
    2_135_885_998,
    2_141_676_973,
    2_144_578_345,
    2_146_030_505,
    2_146_756_953,
    2_147_120_270,
    2_147_301_951,
    2_147_392_798,
    2_147_438_222,
    2_147_460_935,
    2_147_472_292,
    2_147_477_970,
    2_147_480_809,
    2_147_482_228,
    2_147_482_938,
    2_147_483_293,
    2_147_483_471,
    2_147_483_559,
    2_147_483_604,
    2_147_483_626,
];

/// Return (position / width)^(gamma / 100) in Q31. The enclosing interval
/// guarantees 0 <= position < width and gamma <= 200. The smallest nonzero
/// supported ratio exceeds 2^-31, including the first 0.1 µg/m³ input.
#[allow(
    clippy::arithmetic_side_effects,
    reason = "The mantissa is below 2^32 before squaring and log2 magnitude is at most 31."
)]
pub(super) fn fraction(position: u32, width: u32, gamma: u16) -> u64 {
    if position == 0 {
        return 0;
    }
    let mut mantissa = (u64::from(position) << 31) / u64::from(width);
    let shift = mantissa.leading_zeros() - 32;
    mantissa <<= shift;
    let mut log = 0u32;
    for _ in 0..BITS {
        mantissa = (mantissa * mantissa) >> 31;
        log <<= 1;
        if mantissa >= 2 * ONE {
            mantissa >>= 1;
            log |= 1;
        }
    }
    let magnitude = u64::from((shift << BITS) - log);
    let exponent = magnitude * u64::from(gamma) / 100;
    let mut result = ONE;
    let mut bit = 1 << (BITS - 1);
    for &factor in &FACTORS {
        if exponent & bit != 0 {
            result = (result * u64::from(factor) + ONE / 2) >> 31;
        }
        bit >>= 1;
    }
    result
        .checked_shr(u32::try_from(exponent >> BITS).unwrap_or(u32::MAX))
        .unwrap_or(0)
}

#[allow(
    clippy::arithmetic_side_effects,
    reason = "Each weighted sum is bounded by u16::MAX times 2^31."
)]
pub(super) fn interpolate(lo: u16, hi: u16, fraction: u64) -> u16 {
    let value = u64::from(lo) * (ONE - fraction) + u64::from(hi) * fraction;
    u16::try_from((value + ONE / 2) >> 31).unwrap_or(u16::MAX)
}

#[cfg(test)]
#[allow(clippy::arithmetic_side_effects)]
mod tests {
    extern crate std;
    use super::*;
    #[test]
    fn halves_are_rounded_up() {
        assert_eq!(interpolate(201, 202, ONE / 2), 202);
        assert_eq!(interpolate(202, 201, ONE / 2), 202);
        assert_eq!(interpolate(201, 202, ONE / 2 - 1), 201);
        assert_eq!(interpolate(200, 202, fraction(1, 2, 200)), 201);
    }
    #[test]
    fn constants_are_rounded_binary_roots() {
        let mut power = 1.0;
        for factor in FACTORS {
            power *= 0.5;
            assert_eq!(
                f64::from(factor),
                (2_f64.powf(-power) * 2_f64.powi(31)).round()
            );
        }
    }

    #[test]
    fn every_supported_exponent_is_monotone_and_within_one_rpm() {
        for gamma in 60..=200 {
            for width in [10, 100, 150, 200, 250, 450, 500, 600, 1000] {
                let mut last = 0;
                for x in 0..width {
                    let actual = interpolate(300, 3000, fraction(x, width, gamma));
                    let expected = 300.0
                        + 2700.0 * (f64::from(x) / f64::from(width)).powf(f64::from(gamma) / 100.0);
                    assert!(
                        actual >= last && (expected.round() - f64::from(actual)).abs() <= 1.0,
                        "{gamma} {x}/{width} {actual} {expected}"
                    );
                    last = actual;
                }
            }
        }
        assert_eq!(fraction(1, 655_350, u16::MAX), 0);
    }
}
