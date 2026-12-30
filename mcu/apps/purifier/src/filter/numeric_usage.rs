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

    pub(crate) fn reset(&mut self) {
        self.half_seconds = 0;
        self.reset_pending = true;
    }

    pub(crate) fn remaining(self, indexed: bool) -> i32 {
        if indexed {
            // The radio reports whole days, but computes life from whole hours.
            let hours = self.half_seconds / (2 * HOUR);
            const LIFE_HOURS: u32 = 291 * 24;
            (LIFE_HOURS.saturating_sub(hours) * 100 / LIFE_HOURS) as i32
        } else {
            // The direct RPM protocol rounds to the nearest percent.
            let minutes = self.half_seconds / 120;
            ((210_000_u32.saturating_sub(minutes) + 1050) / 2100) as i32
        }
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
            self.io.usage.half_seconds = match self.io.board.storage.filter {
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
