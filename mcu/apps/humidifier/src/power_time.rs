//! CA4 2:9 counts whole clock boundaries with power requested. The reference
//! increments it even with zero water and no reported rotation. It is not a
//! motor runtime measurement.

use crate::Humidifier;

/// Keep time since boot separate from the previous checkpoint. A late storage
/// connection can then supply the previous total without losing local ticks.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct PowerTime {
    pub(crate) previous: i32,
    ticks: i32,
    stopped: i32,
    phase_ms: u16,
}

impl PowerTime {
    pub(crate) fn seconds(&self) -> i32 {
        self.previous.saturating_add(self.ticks)
    }

    pub(crate) fn checkpoint(&self) -> i32 {
        self.previous.saturating_add(self.stopped)
    }
}

impl Humidifier {
    /// Advance the application clock, including its fractional phase while off.
    /// The signed wire value saturates instead of wrapping to a negative time.
    pub fn elapse(&mut self, elapsed_ms: u64) {
        let clock = &mut self.power_time;
        let phase = u64::from(clock.phase_ms) + elapsed_ms % 1000;
        clock.phase_ms = (phase % 1000) as u16;
        if self.on {
            let ticks = elapsed_ms / 1000 + phase / 1000;
            clock.ticks = clock
                .ticks
                .saturating_add(i32::try_from(ticks).unwrap_or(i32::MAX));
        }
    }

    /// Cancel demand on an injected trip. Only an explicit OFF request
    /// checkpoints the elapsed time, even while the journal is offline.
    pub fn cancel_request(&mut self) {
        self.on = false;
    }

    pub(crate) fn set_power(&mut self, on: bool) {
        if !on {
            self.power_time.stopped = self.power_time.ticks;
        }
        self.on = on;
    }
}
