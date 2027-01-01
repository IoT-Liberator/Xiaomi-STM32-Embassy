//! Shared filter wear and remaining life for a product's rated capacity.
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
        // A stale sample must not move the boundary into the future.
        // Compare in modular order so a genuine low-word wrap still counts.
        let elapsed = now.wrapping_sub(*since);
        if !(1000..=u32::MAX / 2).contains(&elapsed) {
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

/// Filter capacity and reporting precision, independent of the storage
/// encoding, attached reader and command set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lifetime {
    hours: u16,
    rounding: Rounding,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Rounding {
    Remaining,
    Used,
    NearestFromMinutes,
}

impl Lifetime {
    /// Round down the remaining fraction. The first used hour costs a point.
    #[must_use]
    pub const fn floor_remaining(hours: u16) -> Self {
        Self {
            hours,
            rounding: Rounding::Remaining,
        }
    }

    /// Round down the consumed fraction before subtracting it from 100.
    #[must_use]
    pub const fn floor_used(hours: u16) -> Self {
        Self {
            hours,
            rounding: Rounding::Used,
        }
    }

    /// Round the percentage to the nearest point after whole minutes.
    #[must_use]
    pub const fn nearest_from_minutes(hours: u16) -> Self {
        Self {
            hours,
            rounding: Rounding::NearestFromMinutes,
        }
    }

    /// Full days of capacity before any wear is charged.
    #[must_use]
    pub const fn whole_days(self) -> u16 {
        self.hours / 24
    }

    /// Convert already weighted seconds to the percentage shown to the user.
    /// The two floor conventions count whole hours. The nearest convention
    /// counts whole minutes. Even 65,535 hours times 60 times 100 fits u32.
    #[must_use]
    #[allow(clippy::arithmetic_side_effects, clippy::cast_possible_truncation)]
    pub const fn remaining_percent(self, seconds: u32) -> u8 {
        let hours = self.hours as u32;
        let used = seconds / 3600;
        if used >= hours {
            return 0;
        }
        match self.rounding {
            Rounding::Remaining => ((hours - used) * 100 / hours) as u8,
            Rounding::Used => (100 - used * 100 / hours) as u8,
            Rounding::NearestFromMinutes => {
                let minutes = hours * 60;
                (((minutes - seconds / 60) * 100 + minutes / 2) / minutes) as u8
            }
        }
    }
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
    lifetime: Lifetime,
}
impl FilterAccount {
    /// Minimum lifetime accepted by the v17 settings record.
    pub const LIFE_MIN_HOURS: u16 = 2000;
    /// Maximum lifetime accepted by the v17 settings record.
    pub const LIFE_MAX_HOURS: u16 = 6000;
    /// Default lifetime for an invalid v17 record.
    pub const LIFE_DEFAULT_HOURS: u16 = 3500;

    /// Start with the profile's capacity and rounding, independent of storage.
    #[must_use]
    pub const fn new(used_s: u32, lifetime: Lifetime) -> Self {
        Self {
            half_seconds: (used_s as u64) * 2,
            lifetime,
        }
    }

    /// Restore the v17 counter and its configurable lifetime.
    #[must_use]
    pub const fn from_stored(used_s: u32, max_hours: u32) -> Self {
        Self::new(
            used_s,
            Lifetime::floor_remaining(Self::stored_hours(max_hours)),
        )
    }

    #[allow(clippy::cast_possible_truncation)] // Validated against the u16 bounds.
    const fn stored_hours(hours: u32) -> u16 {
        if hours < Self::LIFE_MIN_HOURS as u32 || hours > Self::LIFE_MAX_HOURS as u32 {
            Self::LIFE_DEFAULT_HOURS
        } else {
            hours as u16
        }
    }

    /// Set whole weighted seconds without changing the product's lifetime.
    pub fn set_use(&mut self, used_s: u32) {
        *self = Self::new(used_s, self.lifetime);
    }

    /// Apply a v17 lifetime value, keeping the rounding and fractional wear.
    pub fn set_max_hours(&mut self, hours: u32) {
        self.lifetime.hours = Self::stored_hours(hours);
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
    /// Returns the active lifetime in hours.
    #[must_use]
    pub const fn max_hours(&self) -> u16 {
        self.lifetime.hours
    }

    /// Active capacity and rounding, including a restored lifetime setting.
    #[must_use]
    pub const fn lifetime(&self) -> Lifetime {
        self.lifetime
    }

    #[allow(clippy::cast_possible_truncation)] // The comparison excludes values above u16.
    const fn used_hours(&self) -> u16 {
        let hours = self.stored_use() / 3600;
        if hours > u16::MAX as u32 {
            u16::MAX
        } else {
            hours as u16
        }
    }

    /// Whole days calculated from remaining hours before percentage rounding.
    #[must_use]
    pub const fn days_left(&self) -> u16 {
        self.max_hours().saturating_sub(self.used_hours()) / 24
    }

    /// Calculates remaining life and weighted hours.
    #[must_use]
    pub const fn life(&self) -> FilterLife {
        let used_hours = self.used_hours();
        FilterLife {
            life_pct: self.lifetime.remaining_percent(self.stored_use()),
            used_hours,
        }
    }
}
