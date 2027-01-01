//! Continuous Auto and Sleep curves (`docs/apps/purifier/auto-curve.md`).
//!
//! The curve maps the one-minute PM2.5 mean to nominal RPM. Custom uses a single
//! quintic Bézier with a global exponent. The anchored response passes
//! through six Auto speed anchors at common PM2.5 concentrations from 0 to 150 µg/m³.
//! Between two anchors
//! `v = yᵢ + (yᵢ₊₁ − yᵢ)·t^γ`; past the last anchor `v = y₅`; a cap then limits `v` to the speed
//! of one anchor. The host may move anchors 1–5 by an offset.
//!
//! Auto uses the boot curve as soon as the unit has valid speed calibration. A host may
//! customize the two parameter sets independently.

mod bezier;

/// How PM2.5 maps to RPM. Gas uses its own anchored response.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Response {
    /// Factory presets, Sleep and the power-on curve.
    #[default]
    Anchored,
    /// The shared Home and Away Custom profile.
    Bezier,
}

impl Response {
    /// Apply the selected shape to one PM2.5 value, using the same motor
    /// range and cap for the local reading and every external source.
    #[must_use]
    pub fn rpm(
        self,
        x: [i16; ANCHORS],
        y: [u16; ANCHORS],
        params: CurveParams,
        pm25_x10: u16,
    ) -> u16 {
        match self {
            Self::Anchored => command(x, y, params, pm25_x10),
            Self::Bezier => {
                let [min, .., max] = y;
                let fraction = bezier::response(x, pm25_x10, params.gamma_x100);
                gamma::interpolate(min, max, fraction).min(cap_speed(y, params.cap))
            }
        }
    }
}

/// Number of anchors.
pub const ANCHORS: usize = 6;
/// The Elite motor's factory Auto speeds define the shared curve shape.
/// Every motor spans the same fractions of its own usable range.
pub const REFERENCE_AUTO_RPM: [u16; ANCHORS] = [470, 900, 1150, 1250, 1400, 1700];

/// Map the reference fractions to an ordered calibration in nominal RPM.
/// Use integer half-up interpolation, including for a single-speed range.
pub(crate) fn auto_targets(minimum: u16, maximum: u16) -> [u16; ANCHORS] {
    let [low, .., high] = REFERENCE_AUTO_RPM;
    let rise = u32::from(maximum.saturating_sub(minimum));
    let width = u32::from(high.saturating_sub(low));
    REFERENCE_AUTO_RPM
        .map(|speed| linear_speed(minimum, rise, u32::from(speed.saturating_sub(low)), width))
}

/// Shared PM2.5 curve anchors in µg/m³.
pub const PM25_ANCHORS: [u16; ANCHORS] = {
    let [a, b, c, d, e] = crate::indicator::AIR_QUALITY_PM25_LIMITS;
    [0, a, b, c, d, e]
};
/// Smallest γ, times 100.
pub const GAMMA_X100_MIN: u16 = 60;
/// Largest γ, times 100.
pub const GAMMA_X100_MAX: u16 = 200;
/// Most negative offset in µg/m³.
pub const OFFSET_MIN: i8 = -20;
/// Largest offset in µg/m³.
pub const OFFSET_MAX: i8 = 40;
/// Lowest PM2.5 of anchor 1 after the offset.
pub const FIRST_ANCHOR_MIN: i16 = 10;
/// Cap index meaning "no cap".
pub const CAP_NONE: u8 = 5;

/// Which parameter set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveSet {
    /// Used in Auto.
    Auto,
    /// Used in Sleep.
    Sleep,
}

/// Parameters of one curve, as the host sends them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurveParams {
    /// γ times 100, 60..=200.
    pub gamma_x100: u16,
    /// Offset of anchors 1–5 in µg/m³, −20..=40.
    pub offset: i8,
    /// Index of the anchor whose speed caps the curve, 0..=5; 5 is no cap.
    pub cap: u8,
}

impl CurveParams {
    /// Boot parameters of the Auto set: linear, no offset, no cap.
    pub const AUTO_DEFAULT: Self = Self {
        gamma_x100: 100,
        offset: 0,
        cap: CAP_NONE,
    };
    /// Boot parameters of the Sleep set: linear, no offset, capped at the sleep speed.
    pub const SLEEP_DEFAULT: Self = Self {
        gamma_x100: 100,
        offset: 0,
        cap: 0,
    };

    /// Whether γ, the offset and the cap are in their ranges.
    #[must_use]
    pub const fn in_range(self) -> bool {
        self.gamma_x100 >= GAMMA_X100_MIN
            && self.gamma_x100 <= GAMMA_X100_MAX
            && self.offset >= OFFSET_MIN
            && self.offset <= OFFSET_MAX
            && self.cap <= CAP_NONE
    }

    /// The anchors moved by the offset, or `None` unless the parameters are in range and every
    /// segment is at least 1 µg/m³ wide. An offset that would take anchor 1 below
    /// [`FIRST_ANCHOR_MIN`] stops there: boards differ in their first limit, and the choices
    /// of the host do not.
    #[must_use]
    pub fn shifted(self, x: [u16; ANCHORS]) -> Option<[i16; ANCHORS]> {
        if !self.in_range() {
            return None;
        }
        let first = i16::try_from(*x.get(1)?).ok()?;
        let offset = i16::from(self.offset).max(FIRST_ANCHOR_MIN.saturating_sub(first));
        let mut out = [0i16; ANCHORS];
        for (i, (slot, &xi)) in out.iter_mut().zip(x.iter()).enumerate() {
            let xi = i16::try_from(xi).ok()?;
            *slot = if i == 0 { 0 } else { xi.checked_add(offset)? };
        }
        if out.windows(2).any(|w| w.first() >= w.get(1)) {
            return None;
        }
        Some(out)
    }
}

/// The speed that caps a curve.
#[must_use]
pub fn cap_speed(y: [u16; ANCHORS], cap: u8) -> u16 {
    y.get(usize::from(cap))
        .or_else(|| y.last())
        .copied()
        .unwrap_or(0)
}

/// The curve command for a mean of `pm25_x10` tenths of µg/m³, with shifted anchors `x` (from
/// [`CurveParams::shifted`]), anchor speeds `y`, γ and cap (`docs/apps/purifier/auto-curve.md`).
#[must_use]
pub fn command(xs: [i16; ANCHORS], ys: [u16; ANCHORS], params: CurveParams, pm25_x10: u16) -> u16 {
    let cap = cap_speed(ys, params.cap);
    let pm = i32::from(pm25_x10);
    for (x_pair, y_pair) in xs.windows(2).zip(ys.windows(2)) {
        let ([x_lo, x_hi], [y_lo, y_hi]) = (x_pair, y_pair) else {
            break;
        };
        let low_x10 = i32::from(*x_lo).saturating_mul(10);
        let high_x10 = i32::from(*x_hi).saturating_mul(10);
        if !(low_x10..high_x10).contains(&pm) {
            continue;
        }
        let speed = if params.gamma_x100 == 100 && low_x10 >= 0 && y_lo <= y_hi {
            let position = pm.abs_diff(low_x10);
            let width = high_x10.abs_diff(low_x10);
            let rise = u32::from(y_hi.saturating_sub(*y_lo));
            linear_speed(*y_lo, rise, position, width)
        } else {
            let fraction = gamma::fraction(
                pm.abs_diff(low_x10),
                high_x10.abs_diff(low_x10),
                params.gamma_x100,
            );
            gamma::interpolate(*y_lo, *y_hi, fraction)
        };
        return speed.min(cap);
    }
    ys.last().copied().unwrap_or(0).min(cap)
}

fn linear_speed(low: u16, rise: u32, position: u32, width: u32) -> u16 {
    // Position and rise each fit in u16. Round by the remainder so half-up does
    // not require adding half the width to a possibly near-u32::MAX product.
    let numerator = rise.wrapping_mul(position);
    let units = numerator.checked_div(width).unwrap_or(0);
    let remainder = numerator.wrapping_sub(units.wrapping_mul(width));
    let rounded = units.saturating_add(u32::from(remainder.saturating_mul(2) >= width));
    low.saturating_add(u16::try_from(rounded).unwrap_or(u16::MAX))
}

mod gamma;
