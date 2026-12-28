//! Buzzer requests from controls and power transitions.
use crate::Instant;

/// Duration in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct BeepConfig {
    /// Duration of a button chirp.
    pub chirp_ms: u16,
}
/// Current output and its next transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Output {
    /// Whether to drive the buzzer.
    pub sounding: bool,
    /// Next required poll, or none when idle.
    pub next: Option<Instant>,
}
#[derive(Clone, Copy, Debug)]
enum Pattern {
    Idle,
    Chirp(Instant),
}
/// Time-based buzzer pattern generator.
#[derive(Debug)]
pub struct Beeper {
    cfg: BeepConfig,
    pattern: Pattern,
}
impl Beeper {
    /// Create an idle generator.
    #[must_use]
    pub const fn new(cfg: BeepConfig) -> Self {
        Self {
            cfg,
            pattern: Pattern::Idle,
        }
    }
    /// Start a chirp, in place of one that still sounds.
    pub fn chirp(&mut self, now: Instant) {
        self.pattern = Pattern::Chirp(Instant::from_millis(
            now.as_millis().saturating_add(u64::from(self.cfg.chirp_ms)),
        ));
    }
    /// End the chirp.
    pub fn silence(&mut self) {
        self.pattern = Pattern::Idle;
    }
    /// Evaluate the pattern at the supplied monotonic time.
    pub fn poll(&mut self, now: Instant) -> Output {
        let idle = Output {
            sounding: false,
            next: None,
        };
        match self.pattern {
            Pattern::Idle => idle,
            Pattern::Chirp(end) => {
                if now >= end {
                    self.silence();
                    idle
                } else {
                    Output {
                        sounding: true,
                        next: Some(end),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn at(ms: u64) -> Instant {
        Instant::from_millis(ms)
    }
    fn config() -> BeepConfig {
        BeepConfig { chirp_ms: 60 }
    }

    #[test]
    fn a_new_chirp_replaces_the_old_one() {
        let mut b = Beeper::new(config());
        b.chirp(at(0));
        b.chirp(at(50));
        assert!(b.poll(at(109)).sounding);
        assert!(!b.poll(at(110)).sounding);
        assert_eq!(b.poll(at(110)).next, None);
    }

    #[test]
    fn a_length_of_zero_makes_no_sound() {
        let mut b = Beeper::new(BeepConfig { chirp_ms: 0 });
        b.chirp(at(0));
        assert!(!b.poll(at(0)).sounding);
    }

    proptest! {
        #[test]
        fn repeated_chirps_never_sound_longer_than_one(
            start in 0u64..1_000_000,
            last in 0u64..1000,
            duration in 0u16..200,
        ) {
            let mut b = Beeper::new(BeepConfig { chirp_ms: duration });
            b.chirp(at(start));
            b.chirp(at(start.saturating_add(last)));
            let end = start.saturating_add(last).saturating_add(u64::from(duration));
            let mut sounding_ms = 0u64;
            for offset in 0..u64::from(duration).saturating_add(20) {
                let now = start.saturating_add(last).saturating_add(offset);
                if b.poll(at(now)).sounding {
                    sounding_ms = sounding_ms.saturating_add(1);
                }
            }
            prop_assert!(sounding_ms <= u64::from(duration));
            b.chirp(at(start.saturating_add(last)));
            if duration > 0 {
                prop_assert!(b.poll(at(end.saturating_sub(1))).sounding);
            }
            prop_assert!(!b.poll(at(end)).sounding);
        }
    }
}
