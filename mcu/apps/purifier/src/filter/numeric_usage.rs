//! Filter wear for segment panels without an RFID-backed account.
//! Use the common pollution weights. Convert to each radio's units only
//! when reporting, and to EEPROM units only in the storage codec.
use crate::{Appliance, Numeric};
use purifier_core::filter::Wear;

const UNKNOWN: u32 = u32::MAX;
const DAY: u32 = 86_400;
const HOUR: u32 = 3600;

/// Weighted half-seconds in the transactional MIoT snapshot. The polling
/// loop owns the clock, so cloning a batch cannot advance it twice.
#[derive(Clone, Copy)]
pub(crate) struct NumericUsage(u32);

impl NumericUsage {
    const EMPTY: Self = Self(UNKNOWN);

    pub(crate) fn initial(indexed: bool) -> Self {
        if indexed { Self::EMPTY } else { Self(0) }
    }

    pub(crate) fn second(&mut self, wear: Wear) {
        if self.0 != UNKNOWN {
            self.0 = self.0.saturating_add(wear.half_seconds()).min(UNKNOWN - 1);
        }
    }

    pub(crate) fn reset(&mut self) {
        self.0 = 0;
    }

    pub(crate) fn remaining(self, indexed: bool) -> i32 {
        if indexed {
            // The radio reports whole days, but computes life from whole hours.
            let hours = self.0 / (2 * HOUR);
            const LIFE_HOURS: u32 = 291 * 24;
            (LIFE_HOURS.saturating_sub(hours) * 100 / LIFE_HOURS) as i32
        } else {
            // The direct RPM protocol rounds to the nearest percent.
            let minutes = if self.0 == UNKNOWN { 0 } else { self.0 / 120 };
            ((210_000_u32.saturating_sub(minutes) + 1050) / 2100) as i32
        }
    }

    pub(crate) fn elapsed(self, indexed: bool) -> i32 {
        if indexed {
            (self.0 / (2 * DAY)).min(1000) as i32
        } else if self.0 == UNKNOWN {
            0
        } else {
            (self.0 / (2 * HOUR)) as i32
        }
    }
}

impl Appliance<Numeric> {
    /// A reset accepted while the bus was busy takes precedence. An erased
    /// indexed record reports exhausted until an explicit filter change.
    pub fn restore_filter(&mut self, seconds: u32) {
        if !self.indexed() || self.io.usage.0 == UNKNOWN {
            self.io.usage = if seconds >= 1000 * DAY && self.indexed() {
                NumericUsage::EMPTY
            } else {
                NumericUsage(seconds.saturating_mul(2).min(UNKNOWN - 1))
            };
        }
    }

    /// Checkpoint after an hour of wear or a completed minute on power-off.
    /// Always persist an explicit reset, even when replacing an erased record.
    pub fn filter_checkpoint(&self, saved: u32) -> Option<u32> {
        let used = self.io.usage.0;
        if used == UNKNOWN {
            return None;
        }
        let seconds = used / 2;
        // The minute record can represent more than our half-second clock.
        // Such a saturated counter is exhausted, never a reset request.
        if seconds < saved && !self.indexed() {
            return None;
        }
        let checkpoint = seconds < saved
            || seconds - saved >= HOUR
            || (!self.settings().power && seconds / 60 != saved / 60);
        checkpoint.then_some(seconds)
    }
}
