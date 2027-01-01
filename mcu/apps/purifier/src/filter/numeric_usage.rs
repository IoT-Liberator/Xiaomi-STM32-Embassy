//! Weighted use and checkpoint policy for an unbound filter.
//! Use the common pollution weights. Convert to each radio's units only
//! when reporting, and to EEPROM units only in the storage codec.
use crate::{Appliance, Numeric};
use purifier_core::filter::Wear;
use purifier_profiles::storage::FilterRecord;

const UNKNOWN: u32 = u32::MAX;
const DAY: u32 = 86_400;
const HOUR: u32 = 3600;

/// Weighted half-seconds, with a separate clock owned by the control pass.
/// A candidate radio snapshot can be copied without advancing wear twice.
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

    pub(crate) fn reset(&mut self) {
        self.half_seconds = 0;
        self.reset_pending = true;
    }

    pub(crate) const fn report_seconds(self) -> u32 {
        self.half_seconds / 2
    }

    /// A reset accepted while the bus was busy takes precedence. Treat a
    /// seconds counter at the 1000-day reporting ceiling as exhausted.
    pub(super) fn restore(&mut self, record: FilterRecord, seconds: u32) {
        if !self.reset_pending {
            self.half_seconds = match record {
                FilterRecord::Seconds if seconds >= 1000 * DAY => UNKNOWN,
                _ => seconds.saturating_mul(2).min(UNKNOWN - 1),
            };
        }
    }

    /// Checkpoint after an hour of wear or a completed minute on power-off.
    /// Always persist an explicit reset, even when replacing an erased record.
    pub(super) fn checkpoint(&mut self, saved: u32, power: bool) -> Option<u32> {
        let used = self.half_seconds;
        if used == UNKNOWN {
            return None;
        }
        let seconds = used / 2;
        // Consume once, even if wear already equals the saved value. A large
        // counter saturating our clock never authorizes a reduction.
        if core::mem::take(&mut self.reset_pending) {
            return (seconds != saved).then_some(seconds);
        }
        let checkpoint =
            seconds.checked_sub(saved)? >= HOUR || (!power && seconds / 60 != saved / 60);
        checkpoint.then_some(seconds)
    }
}

impl Appliance<Numeric> {
    /// Restore the weighted filter count from its decoded EEPROM record.
    pub fn restore_filter(&mut self, seconds: u32) {
        let record = self.io.board().storage.filter;
        self.io.binding.usage.restore(record, seconds);
    }

    /// Checkpoint the unbound filter record when due.
    pub fn filter_checkpoint(&mut self, saved: u32) -> Option<u32> {
        let power = self.settings().power;
        self.io.binding.usage.checkpoint(saved, power)
    }
}
