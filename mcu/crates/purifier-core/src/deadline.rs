//! Hardware-independent deadline state, reload math and event priority.
/// Supervisor polling period in milliseconds.
pub const SUPERVISOR_PERIOD_MS: u32 = 5;
/// An open door stops the fan within 50 ms. Drive is removed at most this long after the last completed supervisor step.
pub const SUPERVISOR_DEADLINE_MS: u32 = 20;
/// Timer ticks per millisecond (10 µs tick).
const TICKS_PER_MS: u32 = 100;
/// Timer register values.
#[derive(Debug, PartialEq, Eq)]
pub struct Reload {
    /// Prescaler.
    pub psc: u16,
    /// Deadline.
    pub arr: u16,
    /// Tick compare.
    pub ccr: u16,
}
impl Reload {
    /// Calculate values for a 10 microsecond timer tick.
    #[must_use]
    pub fn for_clock(timer_hz: u32) -> Option<Self> {
        if timer_hz == 0 || !timer_hz.is_multiple_of(100_000) || timer_hz / 100_000 > 65_536 {
            return None;
        }
        Some(Self {
            psc: u16::try_from((timer_hz / 100_000).checked_sub(1)?).ok()?,
            arr: u16::try_from(SUPERVISOR_DEADLINE_MS * TICKS_PER_MS - 1).ok()?,
            ccr: u16::try_from(SUPERVISOR_PERIOD_MS * TICKS_PER_MS - 1).ok()?,
        })
    }
}
/// Timer status snapshot.
#[derive(Default)]
pub struct Status {
    /// Deadline update flag.
    pub update: bool,
    /// Tick compare flag.
    pub compare: bool,
    /// Counter enabled.
    pub counting: bool,
}
/// Operations needed by the deadline logic.
pub trait DeadlineHw {
    /// Read status.
    fn status(&mut self) -> Status;
    /// Clear only compare.
    fn clear_compare(&mut self);
    /// Restart the count.
    fn restart_count(&mut self);
    /// Enable the counter.
    fn enable(&mut self);
}
/// Latched deadline failure.
#[derive(Debug, PartialEq, Eq)]
pub struct DeadlineMissed;
/// Deadline owner.
pub struct Deadline<H: DeadlineHw> {
    hw: H,
    armed: bool,
}
impl<H: DeadlineHw> Deadline<H> {
    /// Construct an unarmed deadline.
    pub fn new(hw: H) -> Self {
        Self { hw, armed: false }
    }
    /// Feed only if the previous deadline has not elapsed.
    ///
    /// # Errors
    /// A stopped timer or pending update is a missed deadline.
    pub fn feed(&mut self) -> Result<(), DeadlineMissed> {
        if self.armed {
            let status = self.hw.status();
            if status.update || !status.counting {
                return Err(DeadlineMissed);
            }
        }
        self.hw.restart_count();
        if !self.armed {
            self.hw.enable();
            self.armed = true;
        }
        Ok(())
    }
}
/// Interrupt event.
#[derive(Debug, PartialEq, Eq)]
pub enum TickEvent {
    /// No event.
    None,
    /// Periodic tick.
    Tick,
    /// Deadline elapsed.
    DeadlineMissed,
}
/// Decode an interrupt without clearing a simultaneous expiry.
pub fn classify<H: DeadlineHw>(hw: &mut H) -> TickEvent {
    let status = hw.status();
    if status.update {
        TickEvent::DeadlineMissed
    } else if status.compare {
        hw.clear_compare();
        TickEvent::Tick
    } else {
        TickEvent::None
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{vec, vec::Vec};
    #[derive(Default)]
    struct Mock {
        status: Status,
        calls: Vec<&'static str>,
    }
    impl DeadlineHw for Mock {
        fn status(&mut self) -> Status {
            Status {
                update: self.status.update,
                compare: self.status.compare,
                counting: self.status.counting,
            }
        }
        fn clear_compare(&mut self) {
            self.calls.push("clear");
            self.status.compare = false;
        }
        fn restart_count(&mut self) {
            self.calls.push("restart");
        }
        fn enable(&mut self) {
            self.calls.push("enable");
        }
    }
    #[test]
    fn the_reload_values_give_the_deadline_at_every_clock() {
        assert_eq!(
            Reload::for_clock(56_000_000),
            Some(Reload {
                psc: 559,
                arr: 1999,
                ccr: 499
            })
        );
        assert_eq!(
            Reload::for_clock(72_000_000),
            Some(Reload {
                psc: 719,
                arr: 1999,
                ccr: 499
            })
        );
        assert_eq!(
            Reload::for_clock(120_000_000),
            Some(Reload {
                psc: 1199,
                arr: 1999,
                ccr: 499
            })
        );
        assert_eq!(Reload::for_clock(0), None);
        assert_eq!(Reload::for_clock(100_001), None);
    }
    #[test]
    fn a_missed_deadline_cannot_be_fed_again() {
        let mut d = Deadline::new(Mock::default());
        assert_eq!(d.feed(), Ok(()));
        assert_eq!(d.hw.calls, vec!["restart", "enable"]);
        d.hw.calls.clear();
        d.hw.status.counting = true;
        assert_eq!(d.feed(), Ok(()));
        assert_eq!(d.hw.calls, vec!["restart"]);
        d.hw.calls.clear();
        d.hw.status.update = true;
        assert_eq!(d.feed(), Err(DeadlineMissed));
        assert_eq!(d.hw.calls, [] as [&str; 0]);
        d.hw.status.update = false;
        d.hw.status.counting = false;
        assert_eq!(d.feed(), Err(DeadlineMissed));
        assert_eq!(d.hw.calls, [] as [&str; 0]);
    }
    #[test]
    fn a_miss_goes_before_a_tick_and_stays_set() {
        let mut hw = Mock::default();
        hw.status.update = true;
        hw.status.compare = true;
        assert_eq!(classify(&mut hw), TickEvent::DeadlineMissed);
        assert_eq!(hw.calls, [] as [&str; 0]);
        hw.status.update = false;
        assert_eq!(classify(&mut hw), TickEvent::Tick);
        assert_eq!(hw.calls, vec!["clear"]);
        assert_eq!(classify(&mut hw), TickEvent::None);
    }
}
