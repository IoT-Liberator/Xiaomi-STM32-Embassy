//! Filter wear for segment panels without an RFID-backed account.
//! Use the common pollution weights. Convert to each radio's units only
//! when reporting, and to EEPROM units only in the storage codec.
use crate::{Appliance, Numeric};
use purifier_core::filter::Wear;
use purifier_profiles::storage::FilterRecord;

const UNKNOWN: u32 = u32::MAX;
const DAY: u32 = 86_400;
const HOUR: u32 = 3600;

/// Weighted half-seconds in the transactional MIoT snapshot. The polling
/// loop owns the clock, so cloning a batch cannot advance it twice.
#[derive(Clone, Copy)]
pub(crate) struct NumericUsage {
    half_seconds: u32,
    reset_pending: bool,
}

impl NumericUsage {
    pub(crate) fn initial(record: FilterRecord) -> Self {
        Self {
            half_seconds: match record {
                FilterRecord::MinutesWithCrc => 0,
                FilterRecord::Seconds => UNKNOWN,
            },
            reset_pending: false,
        }
    }

    pub(crate) fn second(&mut self, wear: Wear) {
        if self.half_seconds != UNKNOWN {
            self.half_seconds = self
                .half_seconds
                .saturating_add(wear.half_seconds())
                .min(UNKNOWN - 1);
        }
    }

    #[cfg(any(feature = "board", test))]
    pub(crate) const fn available(self) -> bool {
        self.half_seconds != UNKNOWN
    }

    #[cfg(any(feature = "board", test))]
    pub(crate) fn project(&mut self, seconds: Option<u32>) {
        self.half_seconds =
            seconds.map_or(UNKNOWN, |value| value.saturating_mul(2).min(UNKNOWN - 1));
    }

    #[cfg(any(feature = "board", test))]
    pub(crate) fn take_reset(&mut self) -> bool {
        core::mem::take(&mut self.reset_pending)
    }

    pub(crate) fn reset(&mut self) {
        self.half_seconds = 0;
        self.reset_pending = true;
    }

    pub(crate) fn remaining(self, rating: purifier_core::filter::Lifetime) -> i32 {
        i32::from(rating.remaining_percent(self.half_seconds / 2))
    }

    pub(crate) fn elapsed(self, indexed: bool) -> i32 {
        if indexed {
            (self.half_seconds / (2 * DAY)).min(1000) as i32
        } else {
            (self.half_seconds / (2 * HOUR)) as i32
        }
    }
}

impl Appliance<Numeric> {
    /// A reset accepted while the bus was busy takes precedence. Treat a
    /// seconds counter at the 1000-day reporting ceiling as exhausted.
    pub fn restore_filter(&mut self, seconds: u32) {
        if !self.io.usage.reset_pending {
            self.io.usage.half_seconds = match self.io.board().storage.filter {
                FilterRecord::Seconds if seconds >= 1000 * DAY => UNKNOWN,
                _ => seconds.saturating_mul(2).min(UNKNOWN - 1),
            };
        }
    }

    /// Checkpoint after an hour of wear or a completed minute on power-off.
    /// Always persist an explicit reset, even when replacing an erased record.
    pub fn filter_checkpoint(&mut self, saved: u32) -> Option<u32> {
        let used = self.io.usage.half_seconds;
        if used == UNKNOWN {
            return None;
        }
        let seconds = used / 2;
        // Consume once, even if wear already equals the saved value. A large
        // counter saturating our clock never authorizes a reduction.
        if core::mem::take(&mut self.io.usage.reset_pending) {
            return (seconds != saved).then_some(seconds);
        }
        let checkpoint = seconds.checked_sub(saved)? >= HOUR
            || (!self.settings().power && seconds / 60 != saved / 60);
        checkpoint.then_some(seconds)
    }
}
