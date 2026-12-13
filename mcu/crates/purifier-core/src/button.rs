//! Time-qualified push button actions.
use crate::Instant;
/// Button timing in milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct ButtonConfig {
    /// Stable time required for a transition.
    pub debounce_ms: u32,
    /// Time held after qualification for a long press.
    pub long_press_ms: u32,
}
/// A qualified button action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Released before the long threshold.
    Short,
    /// Held through the long threshold.
    Long,
}
/// Qualifies samples and emits at most one action per press.
#[derive(Debug)]
pub struct Button {
    cfg: ButtonConfig,
    state: Option<bool>,
    candidate: Option<(bool, Instant)>,
    press: Option<Instant>,
    long_sent: bool,
}
impl Button {
    /// Create a button with an initially unknown state.
    #[must_use]
    pub const fn new(cfg: ButtonConfig) -> Self {
        Self {
            cfg,
            state: if cfg!(feature = "mutant-button-held-at-start") {
                Some(false)
            } else {
                None
            },
            candidate: None,
            press: None,
            long_sent: false,
        }
    }
    /// Debounced level: `Some(true)` while pressed; `None` until the first sample.
    #[must_use]
    pub const fn level(&self) -> Option<bool> {
        self.state
    }

    /// Sample the physical input at a monotonic timestamp.
    pub fn sample(&mut self, now: Instant, pressed: bool) -> Option<Press> {
        if self.state == Some(pressed) {
            self.candidate = None;
        } else {
            let since = match self.candidate {
                Some((value, since)) if value == pressed => since,
                _ => {
                    self.candidate = Some((pressed, now));
                    now
                }
            };
            if cfg!(feature = "mutant-button-no-debounce")
                || now.millis_since(since) >= u64::from(self.cfg.debounce_ms)
            {
                let previous = self.state.replace(pressed);
                self.candidate = None;
                if previous.is_some() {
                    if pressed {
                        self.press = Some(now);
                        self.long_sent = false;
                    } else {
                        let active = self.press.take().is_some();
                        if active
                            && (!self.long_sent || cfg!(feature = "mutant-button-short-after-long"))
                        {
                            return Some(Press::Short);
                        }
                    }
                }
            }
        }
        if pressed
            && self.state == Some(true)
            && !self.long_sent
            && self
                .press
                .is_some_and(|start| now.millis_since(start) >= u64::from(self.cfg.long_press_ms))
        {
            self.long_sent = true;
            return Some(Press::Long);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(n: u64) -> Instant {
        Instant::from_millis(n)
    }
    fn button() -> Button {
        Button::new(ButtonConfig {
            debounce_ms: 10,
            long_press_ms: 20,
        })
    }
    #[test]
    fn short_long_bounce_and_boundaries() {
        let mut b = button();
        assert_eq!(b.sample(at(0), false), None);
        assert_eq!(b.sample(at(10), false), None);
        assert_eq!(b.sample(at(11), true), None);
        assert_eq!(b.sample(at(21), true), None);
        assert_eq!(b.sample(at(22), false), None);
        assert_eq!(b.sample(at(25), true), None);
        assert_eq!(b.sample(at(26), false), None);
        assert_eq!(b.sample(at(36), false), Some(Press::Short));
        assert_eq!(b.sample(at(37), true), None);
        assert_eq!(b.sample(at(47), true), None);
        assert_eq!(b.sample(at(66), true), None);
        assert_eq!(b.sample(at(67), true), Some(Press::Long));
        assert_eq!(b.sample(at(68), true), None);
        assert_eq!(b.sample(at(69), false), None);
        assert_eq!(b.sample(at(79), false), None);
    }
    #[test]
    fn startup_held_and_burst() {
        let mut b = button();
        b.sample(at(0), true);
        b.sample(at(10), true);
        assert_eq!(b.sample(at(100), true), None);
        b.sample(at(101), false);
        assert_eq!(b.sample(at(111), false), None);
        for _ in 0..3 {
            assert_eq!(b.sample(at(112), true), None);
        }
        assert_eq!(b.sample(at(113), false), None);
        b.sample(at(120), true);
        b.sample(at(130), true);
        b.sample(at(131), false);
        assert_eq!(b.sample(at(141), false), Some(Press::Short));
    }
    proptest::proptest! {
        #[test]
        fn sweep(samples in proptest::collection::vec((0u64..15, proptest::bool::ANY), 0..300)) {
            let mut b = button();
            let mut now = 0u64;
            let mut actions = 0u32;
            for (dt, pressed) in samples {
                now = now.saturating_add(dt);
                let old = b.state;
                let candidate = b.candidate;
                let action = b.sample(at(now), pressed);
                if old == Some(false) && b.state == Some(true) {
                    actions = 0;
                    proptest::prop_assert!(candidate.is_some_and(|(value, since)| value && at(now).millis_since(since) >= 10));
                }
                if action.is_some() {
                    actions = actions.saturating_add(1);
                    proptest::prop_assert!(actions <= 1);

                }
            }
        }
    }
}
