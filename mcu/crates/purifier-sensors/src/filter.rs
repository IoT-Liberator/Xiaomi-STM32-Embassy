//! Running-time accounting and filter identity. The scheduler supplies a tick
//! per second. The profile chooses the weight, tag policy and CADR conversion.
use crate::rfid::TagRead;
use purifier_core::{FilterAccount, FilterLife};

/// A change to a readable tag. Both outcomes associate its UID with the account.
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
    /// Restore the persistent counters. The first tag after boot is always new.
    #[must_use]
    pub const fn from_stored(used_s: u32, max_hours: u32) -> Self {
        Self {
            account: FilterAccount::from_stored(used_s, max_hours),
            passes: 0,
            seeded_by: None,
        }
    }

    /// The profile receives the UID comparison, tag use and current use.
    /// Ignore repeat scans. An unreadable new tag cannot receive write-back.
    pub fn reconcile(
        &mut self,
        tag: TagRead,
        known: Option<[u8; 7]>,
        accept: impl FnOnce(bool, u32, u32) -> bool,
    ) -> Option<Decision> {
        if self.seeded_by == Some(tag.uid) {
            return None;
        }
        // A new UID cancels write-back immediately. Only a complete read
        // consumes that replacement, so a later valid sample can seed it.
        self.seeded_by = None;
        let tag_s = tag.use_s?;
        let other_filter = known.is_some_and(|uid| uid != tag.uid);
        let adopted = accept(other_filter, tag_s, self.stored_use());
        if adopted {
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
        self.account = FilterAccount::from_stored(used_s, u32::from(self.account.max_hours()));
    }

    /// Change lifetime, keeping the whole seconds that can be stored.
    pub fn set_max_hours(&mut self, max_hours: u32) {
        self.account = FilterAccount::from_stored(self.stored_use(), max_hours);
    }

    /// One tick. Only applied fan drive produces a weight. The profile computes
    /// volume from demand at the save boundary, independently of the applied drive.
    pub fn tick(
        &mut self,
        weight: Option<u32>,
        pm25: Option<u16>,
        requested_hz: u32,
        volume: impl FnOnce(u32, u32) -> u32,
    ) -> Option<Statistics> {
        self.account.weighted_second(weight?);
        self.passes = self.passes.saturating_add(1);
        if self.passes < EVERY {
            return None;
        }
        self.passes = 0;
        Some(Statistics {
            running_s: EVERY,
            volume: volume(EVERY, requested_hz),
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

    /// Visible filter life.
    #[must_use]
    pub const fn life(&self) -> FilterLife {
        self.account.life()
    }
}
