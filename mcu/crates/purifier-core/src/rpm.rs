//! Measured motor speed for `Telemetry::Motor` (curve specification §3.10).
//!
//! The supervisor already takes the tach pulses at every step; the meter adds those same counts
//! over one-second windows, so no second counter competes for the pulses.

/// Window in milliseconds.
pub const WINDOW_MS: u64 = 1_000;

/// Speed from the pulses of one-second windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RpmMeter {
    pulses_per_rev: u32,
    start_ms: Option<u64>,
    pulses: u32,
}

impl RpmMeter {
    /// Meter for a tach with `pulses_per_rev` pulses per revolution (at least 1).
    #[must_use]
    pub const fn new(pulses_per_rev: u32) -> Self {
        Self {
            pulses_per_rev: if pulses_per_rev == 0 {
                1
            } else {
                pulses_per_rev
            },
            start_ms: None,
            pulses: 0,
        }
    }

    /// Add the pulses of one supervisor step at `now_ms`; returns the speed in rpm when a window
    /// closes.
    pub fn add(&mut self, now_ms: u64, pulses: u32) -> Option<u16> {
        let start = *self.start_ms.get_or_insert(now_ms);
        self.pulses = self.pulses.saturating_add(pulses);
        let elapsed = now_ms.saturating_sub(start);
        if elapsed < WINDOW_MS {
            return None;
        }
        // Pulses per second × 60 / pulses per revolution, over the actual window length.
        let rpm = u64::from(self.pulses)
            .saturating_mul(60_000)
            .checked_div(elapsed.saturating_mul(u64::from(self.pulses_per_rev)))
            .unwrap_or(0);
        self.start_ms = Some(now_ms);
        self.pulses = 0;
        Some(u16::try_from(rpm).unwrap_or(u16::MAX))
    }
}
