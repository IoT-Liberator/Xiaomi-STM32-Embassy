//! Continuous Auto and Sleep curves (curve specification §3.1–§3.5).
//!
//! The curve maps the one-minute PM2.5 mean to a motor command, in the units of the speed
//! table. It passes through six anchors: (0, y₀), (35, y₁), (x₂, y₂), (115, y₃), (150, y₄) and
//! (250, y₅), where x₂ is the stock "good" threshold from the EEPROM and yᵢ the six stock level
//! speeds. Between two anchors `v = yᵢ + (yᵢ₊₁ − yᵢ)·t^γ`; past the last anchor `v = y₅`; a cap
//! then limits `v` to the speed of one anchor. The host may move anchors 1–5 by an offset.
//!
//! The curve runs only while [`curve_active`] holds: a recognised EEPROM, a speed table that
//! validates, a board qualified on the bench, and six level speeds that fit the motor range,
//! never fall, and start at the sleep speed. Otherwise Auto and Sleep keep the stock bands.

/// Number of anchors.
pub const ANCHORS: usize = 6;
/// PM2.5 of the anchors in µg/m³; anchor 2 is replaced by the EEPROM threshold.
pub const STOCK_X: [u16; ANCHORS] = [0, 35, 75, 115, 150, 250];
/// Lowest EEPROM threshold taken as anchor 2.
pub const X2_MIN: u32 = 36;
/// Highest EEPROM threshold taken as anchor 2.
pub const X2_MAX: u32 = 114;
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

    /// The anchors moved by the offset, or `None` unless the parameters are in range, anchor 1
    /// stays at [`FIRST_ANCHOR_MIN`] or more, and every segment is at least 1 µg/m³ wide.
    #[must_use]
    pub fn shifted(self, x: [u16; ANCHORS]) -> Option<[i16; ANCHORS]> {
        if !self.in_range() {
            return None;
        }
        let offset = i16::from(self.offset);
        let mut out = [0i16; ANCHORS];
        for (i, (slot, &xi)) in out.iter_mut().zip(x.iter()).enumerate() {
            let xi = i16::try_from(xi).ok()?;
            *slot = if i == 0 { 0 } else { xi.checked_add(offset)? };
        }
        let first = *out.get(1)?;
        if first < FIRST_ANCHOR_MIN || out.windows(2).any(|w| w.first() >= w.get(1)) {
            return None;
        }
        Some(out)
    }
}

/// Anchor 2 from the raw EEPROM threshold: the value itself within
/// [`X2_MIN`]..=[`X2_MAX`], otherwise 75.
#[must_use]
pub fn anchor_x(threshold_good_h: Option<u32>) -> [u16; ANCHORS] {
    let mut x = STOCK_X;
    if let Some(raw) = threshold_good_h.filter(|v| (X2_MIN..=X2_MAX).contains(v))
        && let (Some(slot), Ok(value)) = (x.get_mut(2), u16::try_from(raw))
    {
        *slot = value;
    }
    x
}

/// What decides whether the curve runs (§3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activation {
    /// The EEPROM is recognised and passes its integrity checks.
    pub eeprom_ok: bool,
    /// The speed table validated.
    pub table_ok: bool,
    /// The board has a bench qualification table in this build.
    pub qualified: bool,
    /// The six raw level speed words, as stored.
    pub level_speed: Option<[u32; ANCHORS]>,
    /// The sleep speed in use today.
    pub sleep_hz: u16,
    /// Lowest validated motor command.
    pub min_hz: u16,
    /// Highest validated motor command.
    pub max_hz: u16,
}

/// Anchor speeds when every condition of §3.1 holds, else `None` (`curve_active = false`).
#[must_use]
pub fn curve_active(a: Activation) -> Option<[u16; ANCHORS]> {
    if !a.eeprom_ok || !a.table_ok || !a.qualified {
        return None;
    }
    let words = a.level_speed?;
    let range = u32::from(a.min_hz)..=u32::from(a.max_hz);
    // Each word is checked as a u32 before it is narrowed.
    if !words.iter().all(|w| range.contains(w)) {
        return None;
    }
    let mut y = [0u16; ANCHORS];
    for (slot, &w) in y.iter_mut().zip(words.iter()) {
        *slot = u16::try_from(w).ok()?;
    }
    if y.windows(2).any(|w| w.first() > w.get(1)) || y.first() != Some(&a.sleep_hz) {
        return None;
    }
    Some(y)
}

/// The speed that caps a curve.
#[must_use]
pub fn cap_hz(y: [u16; ANCHORS], cap: u8) -> u16 {
    y.get(usize::from(cap))
        .or_else(|| y.last())
        .copied()
        .unwrap_or(0)
}

/// The curve command for a mean of `pm25_x10` tenths of µg/m³, with shifted anchors `x` (from
/// [`CurveParams::shifted`]), anchor speeds `y`, γ and cap (§3.2).
#[must_use]
pub fn command(xs: [i16; ANCHORS], ys: [u16; ANCHORS], params: CurveParams, pm25_x10: u16) -> u16 {
    let pm = f32::from(pm25_x10) / 10.0;
    let gamma = f32::from(params.gamma_x100) / 100.0;
    let mut value = f32::from(ys.last().copied().unwrap_or(0));
    for seg in 0..ANCHORS.saturating_sub(1) {
        let next = seg.saturating_add(1);
        let (Some(&x_lo), Some(&x_hi), Some(&y_lo), Some(&y_hi)) =
            (xs.get(seg), xs.get(next), ys.get(seg), ys.get(next))
        else {
            break;
        };
        let (x_lo, x_hi) = (f32::from(x_lo), f32::from(x_hi));
        if pm >= x_lo && pm < x_hi {
            let frac = (pm - x_lo) / (x_hi - x_lo);
            let rise = f32::from(y_hi) - f32::from(y_lo);
            value = f32::from(y_lo) + rise * libm::powf(frac, gamma);
            break;
        }
    }
    round_half_up(value.min(f32::from(cap_hz(ys, params.cap))))
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is clamped to the u16 range first"
)]
fn round_half_up(v: f32) -> u16 {
    libm::floorf(v.clamp(0.0, f32::from(u16::MAX)) + 0.5) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_follows_the_examples() {
        assert_eq!(round_half_up(201.787), 202);
        assert_eq!(round_half_up(201.5), 202);
        assert_eq!(round_half_up(201.49), 201);
    }
}
