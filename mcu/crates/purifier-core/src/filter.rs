//! Filter wear accounting. The remaining-life calculation follows 0x08018CC4;
//! weighted aggregation follows 0x08018C50 and 0x0800F274.
//! Where the stock routine returns -1 for an exhausted filter, we report 0 percent.

/// Wear incurred per running second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wear {
    /// One weighted second.
    Light,
    /// One and a half weighted seconds.
    Medium,
    /// Two weighted seconds.
    Heavy,
}

impl Wear {
    /// 3H v17 coefficients expressed as half seconds per running second.
    #[must_use]
    pub const fn half_seconds(self) -> u32 {
        match self {
            Self::Light => 2,
            Self::Medium => 3,
            Self::Heavy => 4,
        }
    }
}

/// PM2.5 classes that decide the wear of a running second, as v17 does: its class byte is the
/// PM2.5 band of the six-band table (`0x0800DE6A`..`0x0800DEF2`, thresholds read through
/// `0x08018174`), and its periodic pass counts classes 0–1 as light, 2–3 as medium and 4–5 as
/// heavy (`0x0800F274`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WearBands {
    light_max: u16,
    medium_max: u16,
}
impl WearBands {
    /// From the five band thresholds (stock 35, 75, 115, 150, 250): light up to the second
    /// threshold, medium up to the fourth, heavy above. `None` unless the two used thresholds
    /// are nonzero and ordered.
    #[must_use]
    pub const fn from_thresholds(thresholds: [u16; 5]) -> Option<Self> {
        let [_, light_max, _, medium_max, _] = thresholds;
        if light_max == 0 || light_max > medium_max {
            None
        } else {
            Some(Self {
                light_max,
                medium_max,
            })
        }
    }
    /// The wear of one second: `None` while the fan is stopped. Without a PM2.5 value v17's
    /// class is 0 (it raises a zero reading to 1, below every threshold), so light.
    #[must_use]
    pub const fn classify(&self, running: bool, pm25: Option<u16>) -> Option<Wear> {
        if !running {
            return None;
        }
        Some(match pm25 {
            None => Wear::Light,
            Some(pm) if pm <= self.light_max => Wear::Light,
            Some(pm) if pm <= self.medium_max => Wear::Medium,
            Some(_) => Wear::Heavy,
        })
    }
}
/// Reported filter life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FilterLife {
    /// Remaining percentage.
    pub life_pct: u8,
    /// Weighted hours of use.
    pub used_hours: u16,
}
/// Saturating weighted usage counter.
pub struct FilterAccount {
    half_seconds: u32,
    max_hours: u16,
}
impl FilterAccount {
    /// Minimum accepted lifetime.
    pub const LIFE_MIN_HOURS: u16 = 2000;
    /// Maximum accepted lifetime.
    pub const LIFE_MAX_HOURS: u16 = 6000;
    /// Default lifetime when the stored value is invalid.
    pub const LIFE_DEFAULT_HOURS: u16 = 3500;
    /// Restores weighted seconds and validates the lifetime.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)] // Validated against the u16 bounds.
    pub const fn from_stored(use_weighted_s: u32, max_hours: u32) -> Self {
        let max_hours =
            if max_hours < Self::LIFE_MIN_HOURS as u32 || max_hours > Self::LIFE_MAX_HOURS as u32 {
                Self::LIFE_DEFAULT_HOURS
            } else {
                max_hours as u16
            };
        Self {
            half_seconds: use_weighted_s.saturating_mul(2),
            max_hours,
        }
    }
    /// Accounts for one running second using the 3H v17 coefficients.
    pub fn second(&mut self, wear: Wear) {
        self.weighted_second(wear.half_seconds());
    }
    /// Accumulate the product's weight for one running second.
    pub fn weighted_second(&mut self, half_seconds: u32) {
        self.half_seconds = self.half_seconds.saturating_add(half_seconds);
    }
    /// Returns whole weighted seconds.
    #[must_use]
    pub const fn stored_use(&self) -> u32 {
        self.half_seconds / 2
    }
    /// Returns the validated lifetime in hours.
    #[must_use]
    pub const fn max_hours(&self) -> u16 {
        self.max_hours
    }
    /// Calculates remaining life and weighted hours.
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::arithmetic_side_effects)] // Lifetime is validated nonzero; conversions are bounded.
    pub const fn life(&self) -> FilterLife {
        let hours = self.stored_use() / 3600;
        let used_hours = if hours > u16::MAX as u32 {
            u16::MAX
        } else {
            hours as u16
        };
        let life_pct = if hours >= self.max_hours as u32 {
            0
        } else {
            ((self.max_hours as u32)
                .saturating_sub(hours)
                .saturating_mul(100)
                / self.max_hours as u32) as u8
        };
        FilterLife {
            life_pct,
            used_hours,
        }
    }
}
