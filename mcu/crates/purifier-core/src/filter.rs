//! Shared filter wear and the EEPROM-backed remaining life counter.
//! Both adapters charge only applied drive through `WearClock`. The application
//! in apps/purifier/src/filter/ reconciles RFID in account.rs or translates
//! wear to the radio and EEPROM units for boards without a reader in `numeric_usage.rs`.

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
    /// Half seconds charged per running second.
    #[must_use]
    pub const fn half_seconds(self) -> u32 {
        match self {
            Self::Light => 2,
            Self::Medium => 3,
            Self::Heavy => 4,
        }
    }

    /// Each running second consumes 1, 1.5 or 2 seconds of filter life.
    /// Without a qualified channel, a moving fan still incurs base wear.
    #[must_use]
    pub const fn from_band(running: bool, band: Option<u8>) -> Option<Self> {
        if !running {
            return None;
        }
        Some(match band {
            None | Some(0..=2) => Self::Light,
            Some(3..=4) => Self::Medium,
            _ => Self::Heavy,
        })
    }
}

/// Deadline for one full second of applied motor drive. A stop cancels
/// the unfinished second. Neither power intent nor a radio refresh counts.
#[derive(Default)]
pub struct WearClock {
    since: Option<u32>,
}

impl WearClock {
    /// Start with the drive stopped.
    #[must_use]
    pub const fn new() -> Self {
        Self { since: None }
    }

    /// Charge only complete seconds of applied drive. Resolve the local
    /// pollution band once per second even when polling between UART bytes.
    #[inline]
    pub fn charge(
        &mut self,
        now_ms: u64,
        applied: bool,
        local_band: impl FnOnce() -> Option<u8>,
    ) -> Option<Wear> {
        if self.due(now_ms, applied) {
            Wear::from_band(true, local_band())
        } else {
            None
        }
    }

    /// The low word of the millisecond clock suffices for a one-second
    /// interval. The supervisor stops a stalled control loop within 20 ms.
    #[allow(clippy::cast_possible_truncation)]
    fn due(&mut self, now_ms: u64, applied: bool) -> bool {
        if !applied {
            self.since = None;
            return false;
        }
        let now = now_ms as u32;
        let since = self.since.get_or_insert(now);
        if now.wrapping_sub(*since) < 1000 {
            return false;
        }
        *since = since.wrapping_add(1000);
        true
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
/// Whole seconds shared by the EEPROM and tag accounts. Preserve every
/// valid page value, reserving the all-ones word for erased storage.
#[must_use]
#[allow(clippy::cast_possible_truncation)] // The comparison excludes values above u32.
pub const fn stored_seconds(half_seconds: u64) -> u32 {
    let seconds = half_seconds / 2;
    if seconds >= u32::MAX as u64 {
        u32::MAX - 1
    } else {
        seconds as u32
    }
}

/// Saturating weighted usage counter.
pub struct FilterAccount {
    half_seconds: u64,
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
            half_seconds: (use_weighted_s as u64) * 2,
            max_hours,
        }
    }
    /// Replace the lifetime independently of the fractional usage counter.
    pub fn set_max_hours(&mut self, hours: u32) {
        self.max_hours = Self::from_stored(0, hours).max_hours;
    }

    /// Account for one running second with the common wear weights.
    pub fn second(&mut self, wear: Wear) {
        self.weighted_second(wear.half_seconds());
    }
    /// Accumulate the product's weight for one running second.
    pub fn weighted_second(&mut self, half_seconds: u32) {
        self.half_seconds = self.half_seconds.saturating_add(u64::from(half_seconds));
    }
    /// Returns whole weighted seconds.
    #[must_use]
    pub const fn stored_use(&self) -> u32 {
        stored_seconds(self.half_seconds)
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
