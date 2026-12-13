//! Absolute-time buzzer patterns.
use crate::Instant;

/// Pattern durations in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct BeepConfig {
    /// Duration of a button chirp.
    pub chirp_ms: u16,
    /// Sounding portion of the identify cycle.
    pub identify_on_ms: u16,
    /// Silent portion of the identify cycle.
    pub identify_off_ms: u16,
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
    Identify { start: Instant, end: Instant },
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
    /// Restart a chirp unless identification is active.
    pub fn chirp(&mut self, now: Instant) {
        if !matches!(self.pattern, Pattern::Identify { end, .. } if now < end) {
            self.pattern = Pattern::Chirp(Instant::from_millis(
                now.as_millis().saturating_add(u64::from(self.cfg.chirp_ms)),
            ));
        }
    }
    /// Replace the current pattern with an identify request.
    pub fn identify(&mut self, now: Instant, seconds: u16) {
        self.pattern = if seconds == 0 {
            Pattern::Idle
        } else {
            Pattern::Identify {
                start: now,
                end: Instant::from_millis(
                    now.as_millis()
                        .saturating_add(u64::from(seconds).saturating_mul(1000)),
                ),
            }
        };
    }
    /// Cancel all patterns.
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
            Pattern::Identify { start, end } => {
                if now >= end && !cfg!(feature = "mutant-beep-identify-never-ends") {
                    self.silence();
                    return idle;
                }
                let on = u64::from(self.cfg.identify_on_ms);
                let off = u64::from(self.cfg.identify_off_ms);
                if on == 0 {
                    return Output {
                        sounding: false,
                        next: (end > now).then_some(end),
                    };
                }
                let cycle = on.saturating_add(off);
                let phase = now.millis_since(start).checked_rem(cycle).unwrap_or(0);
                let sounding = phase < on;
                let delta = if off == 0 {
                    u64::MAX
                } else if sounding {
                    on.saturating_sub(phase)
                } else {
                    cycle.saturating_sub(phase)
                };
                let transition = now.as_millis().saturating_add(delta);
                let deadline = if cfg!(feature = "mutant-beep-identify-never-ends") {
                    transition
                } else {
                    transition.min(end.as_millis())
                };
                Output {
                    sounding,
                    next: (deadline > now.as_millis()).then_some(Instant::from_millis(deadline)),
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
        BeepConfig {
            chirp_ms: 60,
            identify_on_ms: 500,
            identify_off_ms: 500,
        }
    }

    #[test]
    fn replacement_chirp_and_zero_lengths() {
        let mut b = Beeper::new(config());
        b.chirp(at(0));
        b.chirp(at(50));
        assert!(b.poll(at(109)).sounding);
        assert!(!b.poll(at(110)).sounding);
        b.identify(at(200), 5);
        b.chirp(at(210));
        assert!(!b.poll(at(700)).sounding);
        b.identify(at(800), 1);
        assert!(!b.poll(at(1800)).sounding);
        b.identify(at(2000), 1);
        b.identify(at(2001), 0);
        assert_eq!(b.poll(at(2001)).next, None);
        let mut b = Beeper::new(BeepConfig {
            identify_on_ms: 0,
            ..config()
        });
        b.identify(at(0), 1);
        assert!(!b.poll(at(0)).sounding);
        let mut b = Beeper::new(BeepConfig {
            identify_off_ms: 0,
            ..config()
        });
        b.identify(at(0), 1);
        assert!(b.poll(at(999)).sounding);
        assert!(!b.poll(at(1000)).sounding);
    }

    proptest! {
        #[test]
        fn absolute_pattern(start in any::<u64>(), seconds in any::<u16>(), elapsed in 0u64..100_000) {
            let mut b = Beeper::new(config());
            b.identify(at(start), seconds);
            let now = start.saturating_add(elapsed);
            let end = start.saturating_add(u64::from(seconds) * 1000);
            let result = b.poll(at(now));
            prop_assert_eq!(result.sounding, seconds != 0 && now < end && now.saturating_sub(start) % 1000 < 500);
            if let Some(next) = result.next { prop_assert!(next > at(now)); }
        }
    }
    proptest! {
        #[test]
        fn chirp_is_bounded(start in 0u64..1_000_000, last in 0u64..1000, duration in 0u16..200) {
            let mut b = Beeper::new(BeepConfig { chirp_ms: duration, ..config() });
            b.chirp(at(start));
            b.chirp(at(start.saturating_add(last)));
            let end = start.saturating_add(last).saturating_add(u64::from(duration));
            let mut sounding_ms = 0u64;
            for offset in 0..u64::from(duration).saturating_add(20) {
                if b.poll(at(start.saturating_add(last).saturating_add(offset))).sounding {
                    sounding_ms = sounding_ms.saturating_add(1);
                }
            }
            prop_assert!(sounding_ms <= u64::from(duration));
            b.chirp(at(start.saturating_add(last)));
            if duration > 0 { prop_assert!(b.poll(at(end.saturating_sub(1))).sounding); }
            prop_assert!(!b.poll(at(end)).sounding);
        }
        #[test]
        fn poll_schedule_and_next(start in 0u64..10000, seconds in 1u16..10, points in proptest::collection::vec(0u64..12000, 0..30)) {
            let mut b = Beeper::new(config());
            b.identify(at(start), seconds);
            let mut times = points;
            times.sort_unstable();
            for offset in times {
                let now = start.saturating_add(offset);
                let mut fresh = Beeper::new(config());
                fresh.identify(at(start), seconds);
                let out = b.poll(at(now));
                prop_assert_eq!(out, fresh.poll(at(now)));
                if let Some(next) = out.next {
                    prop_assert!(next > at(now));
                    let before = next.as_millis().saturating_sub(1);
                    let mut check = Beeper::new(config());
                    check.identify(at(start), seconds);
                    prop_assert_eq!(check.poll(at(before)).sounding, out.sounding);
                    let after = check.poll(next);
                    prop_assert!(after.sounding != out.sounding || after.next.is_none());
                }
            }
        }
    }
}
