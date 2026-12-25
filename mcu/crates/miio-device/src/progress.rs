//! Update progress from `down MIIO_net_change updating <percent>` (an extension of the stock
//! line; the stock form without a percentage still means `updating` with nothing to show).
//!
//! The ESP32 reports where an update is, never an estimate: 0–49 while the image is written,
//! 50 when writing ended before the restart, 51–99 for the diagnostic steps after the restart
//! and 100 once the start-up checks confirmed the new image. Nothing here reads a clock.
//!
//! A session runs from its first percentage until 100 or an explicit new start (0); a restart
//! of the ESP32 and network states in between do not end it, so the panel keeps the highest
//! value reached. A value strictly below the previous one while the previous one was in the
//! boot phase (51–99) is a regression: the red LED stays on for the rest of the session.

/// First diagnostic step after the restart.
const BOOT_FIRST: u8 = 51;
/// The ESP32 confirmed the new image.
pub const DONE: u8 = 100;

/// Progress of the current update session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UpdateProgress {
    /// Last value received in this session.
    last: Option<u8>,
    /// Highest value received in this session.
    max: Option<u8>,
    /// A boot step went backwards in this session.
    regressed: bool,
    /// 100 arrived: the next value starts a new session.
    done: bool,
}

impl UpdateProgress {
    /// No session.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            last: None,
            max: None,
            regressed: false,
            done: false,
        }
    }

    /// One percentage from the ESP32 (0–100; the parser refuses anything else).
    pub fn note(&mut self, percent: u8) {
        let percent = percent.min(DONE);
        if self.done || percent == 0 {
            // A new session: 0 is the explicit start of an update.
            *self = Self::new();
        }
        if let Some(last) = self.last
            && (BOOT_FIRST..DONE).contains(&last)
            && percent < last
        {
            self.regressed = true;
        }
        self.last = Some(percent);
        self.max = Some(self.max.map_or(percent, |max| max.max(percent)));
        if percent == DONE {
            // The session ends: the LED goes back to the air quality.
            self.done = true;
            self.regressed = false;
        }
    }

    /// The percentage the panel shows: the highest reached, `None` with no value received.
    #[must_use]
    pub const fn shown(&self) -> Option<u8> {
        self.max
    }

    /// Last value received in the session.
    #[must_use]
    pub const fn last(&self) -> Option<u8> {
        self.last
    }

    /// The red LED is held for this session.
    #[must_use]
    pub const fn red(&self) -> bool {
        self.regressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(values: &[u8]) -> UpdateProgress {
        let mut p = UpdateProgress::new();
        for &v in values {
            p.note(v);
        }
        p
    }

    #[test]
    fn a_boot_step_going_back_turns_red_and_the_bar_keeps_the_maximum() {
        let mut p = UpdateProgress::new();
        let mut seen = [(None, false); 6];
        for (slot, v) in seen.iter_mut().zip([50, 51, 72, 51, 72, 80]) {
            p.note(v);
            *slot = (p.shown(), p.red());
        }
        assert_eq!(
            seen,
            [
                (Some(50), false),
                (Some(51), false),
                (Some(72), false),
                (Some(72), true),
                (Some(72), true),
                (Some(80), true),
            ]
        );
    }

    #[test]
    fn duplicates_and_writing_steps_never_turn_red() {
        assert!(!run(&[0, 10, 10, 49, 50, 50, 51, 51, 72, 72]).red());
        // Below the boot phase a lower value is not a boot regression.
        assert!(!run(&[30, 20]).red());
        assert!(!run(&[50, 40]).red());
        assert_eq!(run(&[30, 20]).shown(), Some(30));
    }

    #[test]
    fn a_new_start_or_the_confirmation_ends_the_session() {
        let red = run(&[60, 55]);
        assert!(red.red());
        // 0 starts a new update: tracking and the LED are released.
        let mut p = red;
        p.note(0);
        assert_eq!((p.shown(), p.last(), p.red()), (Some(0), Some(0), false));
        // 100 confirms: the LED is released, the panel shows 100, the next value starts over.
        let mut p = run(&[60, 55, 100]);
        assert_eq!((p.shown(), p.red()), (Some(100), false));
        p.note(20);
        assert_eq!((p.shown(), p.red()), (Some(20), false));
    }

    #[test]
    fn nothing_received_shows_nothing() {
        let p = UpdateProgress::new();
        assert_eq!((p.shown(), p.last(), p.red()), (None, None, false));
    }
}
