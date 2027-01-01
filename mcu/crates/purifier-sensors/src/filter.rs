//! Running-time accounting and filter identity. The scheduler supplies a tick
//! per second. The profile chooses the weight, tag policy and CADR conversion.
use crate::rfid::TagRead;
use purifier_core::{FilterAccount, FilterLife, filter::Lifetime};

/// A readable tag was associated with the account or advanced its counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The use read from the tag, in whole weighted seconds.
    pub tag_s: u32,
    /// A previous UID was stored and differs from this one.
    pub other_filter: bool,
    /// The tag supplied the new use. Otherwise keep the account's previous value.
    pub adopted: bool,
}

/// A replacement brings its own use. The same filter or a first tag after
/// v17 may lag behind the EEPROM, in which case the EEPROM takes precedence.
#[must_use]
pub fn accept_replacement_or_newer(other_filter: bool, tag_s: u32, stored_s: u32) -> bool {
    other_filter || tag_s >= stored_s
}

/// Increments to persist at one running-time boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Statistics {
    /// Actual running time, independent of wear.
    pub running_s: u32,
    /// Purified volume from the requested speed, in product units.
    pub volume: u32,
    /// One air-quality sample for the average, zero for an absent sample.
    pub aqi: u32,
}

/// A filter account with a product-specific saving period in running seconds.
pub struct Accounting<const EVERY: u32> {
    account: FilterAccount,
    passes: u32,
    seeded_by: Option<[u8; 7]>,
}

impl<const EVERY: u32> Accounting<EVERY> {
    /// Seed the counter with the profile lifetime before the first tag read.
    #[must_use]
    pub const fn new(used_s: u32, lifetime: Lifetime) -> Self {
        Self {
            account: FilterAccount::new(used_s, lifetime),
            passes: 0,
            seeded_by: None,
        }
    }

    /// Reconcile the current filter by retaining the greater use. The profile
    /// supplies the policy for the first read or a replacement. A repeat scan
    /// requests persistence only when it advances the account.
    pub fn reconcile(
        &mut self,
        tag: TagRead,
        known: Option<[u8; 7]>,
        accept: impl FnOnce(bool, u32, u32) -> bool,
    ) -> Option<Decision> {
        let previous = self.seeded_by.or(known);
        let repeated = self.seeded_by == Some(tag.uid);
        if !repeated {
            // A new UID cancels write-back even if its counter cannot be read.
            self.seeded_by = None;
        }
        let tag_s = tag.use_s.filter(|&use_s| use_s != u32::MAX)?;
        let stored_s = self.stored_use();
        if repeated && tag_s <= stored_s {
            return None;
        }
        let other_filter = previous.is_some_and(|uid| uid != tag.uid);
        let adopted = repeated || accept(other_filter, tag_s, stored_s);
        if adopted && (other_filter || tag_s != stored_s) {
            // Equal whole seconds on the same tag still leave any local half
            // second intact. On a replacement, that fraction belongs to the old tag.
            self.set_use(tag_s);
        }
        self.seeded_by = Some(tag.uid);
        Some(Decision {
            tag_s,
            other_filter,
            adopted,
        })
    }

    /// Reset use and start a fresh reporting interval, retaining the current UID.
    pub fn reset(&mut self) {
        self.set_use(0);
        self.passes = 0;
    }

    /// Set whole weighted seconds while keeping the reporting cadence.
    pub fn set_use(&mut self, used_s: u32) {
        self.account.set_use(used_s);
    }

    /// Apply a v17 lifetime value, preserving fractional wear.
    pub fn set_max_hours(&mut self, max_hours: u32) {
        self.account.set_max_hours(max_hours);
    }

    /// Account one running second and report when a checkpoint is due.
    pub fn charge(&mut self, weight: u32) -> bool {
        self.account.weighted_second(weight);
        self.passes = self.passes.saturating_add(1);
        if self.passes < EVERY {
            return false;
        }
        self.passes = 0;
        true
    }

    /// One tick. Only applied fan drive produces a weight. The profile computes
    /// volume from demand at the save boundary, independently of the applied drive.
    pub fn tick(
        &mut self,
        weight: Option<u32>,
        pm25: Option<u16>,
        requested_rpm: u16,
        volume: impl FnOnce(u32, u16) -> u32,
    ) -> Option<Statistics> {
        if !self.charge(weight?) {
            return None;
        }
        Some(Statistics {
            running_s: EVERY,
            volume: volume(EVERY, requested_rpm),
            aqi: pm25.map_or(0, u32::from),
        })
    }

    /// Identity and value for the next tag scan.
    #[must_use]
    pub fn write_back(&self) -> Option<([u8; 7], u32)> {
        self.seeded_by.map(|uid| (uid, self.stored_use()))
    }

    /// Whole weighted seconds for persistence.
    #[must_use]
    pub const fn stored_use(&self) -> u32 {
        self.account.stored_use()
    }

    /// Active capacity and rounding for projections using different wire units.
    #[must_use]
    pub const fn lifetime(&self) -> Lifetime {
        self.account.lifetime()
    }

    /// Visible filter life.
    #[must_use]
    pub const fn life(&self) -> FilterLife {
        self.account.life()
    }

    /// Whole remaining days, independent of percentage rounding.
    #[must_use]
    pub const fn days_left(&self) -> u16 {
        self.account.days_left()
    }
}
