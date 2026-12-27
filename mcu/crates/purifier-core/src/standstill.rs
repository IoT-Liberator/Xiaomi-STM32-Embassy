//! Continuous quiet-time detection for a stopped fan drive.
use crate::Instant;

/// Tracks how long the stopped drive has been free of tach pulses.
#[derive(Clone, Copy, Debug)]
pub struct Standstill {
    quiet_ms: u32,
    quiet_since: Option<Instant>,
}

impl Standstill {
    /// Create a detector requiring `quiet_ms` of continuous quiet.
    #[must_use]
    pub const fn new(quiet_ms: u32) -> Self {
        Self {
            quiet_ms,
            quiet_since: None,
        }
    }

    /// Observe the drive and pulses since the last observation.
    pub fn step(&mut self, now: Instant, driving: bool, tach_pulses: u32) -> bool {
        if driving || tach_pulses != 0 {
            self.quiet_since = None;
            return false;
        }
        let start = *self.quiet_since.get_or_insert(now);
        now.millis_since(start) >= u64::from(self.quiet_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(ms: u64) -> Instant {
        Instant::from_millis(ms)
    }

    #[test]
    fn standstill_begins_exactly_after_the_quiet_time() {
        let mut s = Standstill::new(100);
        assert!(!s.step(t(10), false, 0));
        assert!(!s.step(t(109), false, 0));
        assert!(s.step(t(110), false, 0));
    }

    #[test]
    fn a_pulse_restarts_the_quiet_time() {
        let mut s = Standstill::new(100);
        assert!(!s.step(t(0), false, 0));
        assert!(!s.step(t(90), false, 1));
        assert!(!s.step(t(91), false, 0));
        assert!(s.step(t(191), false, 0));
    }

    #[test]
    fn a_running_motor_restarts_the_quiet_time() {
        let mut s = Standstill::new(100);
        assert!(!s.step(t(0), false, 0));
        assert!(s.step(t(100), false, 0));
        assert!(!s.step(t(101), true, 0));
        assert!(!s.step(t(102), false, 0));
        assert!(s.step(t(202), false, 0));
    }
}
