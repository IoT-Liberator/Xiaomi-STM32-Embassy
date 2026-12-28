//! Boot attempts survive a warm reset in reserved RAM or backup registers.
//! Each board supplies storage for the same encoded record.
/// Record signature.
pub const MAGIC: u32 = 0xB07A;
/// Attempts before returning to the loader.
pub const LIMIT: u8 = 3;
/// Consecutive slices with supervisor progress needed for a healthy mark.
pub const HEALTHY_SLICES: u8 = 6;
/// Encode a count with its byte complement.
#[must_use]
pub const fn encode(count: u8) -> u32 {
    MAGIC << 16 | (count as u32) << 8 | (!count as u32 & 0xff)
}
/// Decode a valid record.
#[must_use]
pub const fn decode(word: u32) -> Option<u8> {
    let [_, _, count, check] = word.to_be_bytes();
    if word >> 16 == MAGIC && check == !count && count <= LIMIT {
        Some(count)
    } else {
        None
    }
}
/// Why the controller stopped, as `91:7` names it. 0: no reason noted.
pub mod why {
    /// A panic.
    pub const PANIC: u8 = 1;
    /// A fault, or an interrupt without a handler.
    pub const FAULT: u8 = 2;
    /// The motor's supervisor missed its deadline.
    pub const DEADLINE: u8 = 3;
    /// Reserved on the wire for older images that stopped without a host answer.
    pub const NO_HOST: u8 = 4;
    /// The hand-over to the loader for an update.
    pub const HAND_OVER: u8 = 5;
}
/// The part of the firmware that began last, as `91:7` names it. 0: the start.
pub mod step {
    /// Host and sensor bytes.
    pub const INPUT: u8 = 1;
    /// Keys.
    pub const KEYS: u8 = 2;
    /// Sensors to motor.
    pub const CONTROL: u8 = 3;
    /// Lines to the host.
    pub const HOST: u8 = 4;
    /// Settings memory and filter tag.
    pub const STORAGE: u8 = 5;
    /// Climate sensor.
    pub const CLIMATE: u8 = 6;
    /// Display.
    pub const DISPLAY: u8 = 7;
    /// Between two passes.
    pub const IDLE: u8 = 8;
}
/// Whether a run ended by itself. A wanted reset did not, and a hand-over counts as
/// wanted however it ends.
#[must_use]
pub const fn stopped(watchdog: bool, why: u8) -> bool {
    why != why::HAND_OVER && (watchdog || matches!(why, why::PANIC | why::FAULT | why::DEADLINE))
}
/// A byte in a word of retained RAM, with a tag and its complement.
#[must_use]
pub const fn tagged(tag: u16, value: u8) -> u32 {
    (tag as u32) << 16 | (value as u32) << 8 | (!value as u32 & 0xff)
}
/// The byte of a word that [`tagged`] made.
#[must_use]
pub const fn untagged(tag: u16, word: u32) -> Option<u8> {
    let [_, _, value, check] = word.to_be_bytes();
    if word >> 16 == tag as u32 && check == !value {
        Some(value)
    } else {
        None
    }
}
/// Late stops, those of a healthy application, after which it stays stopped until a
/// power cycle.
pub const LATE_LIMIT: u8 = 3;
/// Good running that clears the count of late stops, in milliseconds.
pub const GOOD_MS: u64 = 600_000;
/// What a start does about the stop before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Late {
    /// Late stops so far.
    pub count: u8,
    /// Stay stopped until a power cycle.
    pub halt: bool,
}
/// Judge a start. `healthy`: the run before it had its mark. `stopped`: a watchdog, a
/// panic or a fault ended that run, not a wanted reset.
#[must_use]
pub const fn on_late_stop(count: u8, healthy: bool, stopped: bool) -> Late {
    let count = if healthy && stopped {
        count.saturating_add(1)
    } else {
        count
    };
    Late {
        count,
        halt: healthy && stopped && count >= LATE_LIMIT,
    }
}
/// Action after stopping the fan. A counted start resets, and the next one judges it. An
/// invalid record halts because there is nothing to count with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterFault {
    /// Request a system reset.
    Reset,
    /// Halt until power cycle.
    Halt,
}
/// Decide from the retained boot record.
#[must_use]
pub const fn after_fault(word: u32) -> AfterFault {
    match decode(word) {
        Some(_) => AfterFault::Reset,
        None => AfterFault::Halt,
    }
}
/// Boot stage decision.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Continue to the runtime.
    Start,
    /// Return control to the loader.
    ReturnToLoader,
}
/// Model the assembly stage.
#[must_use]
pub const fn on_boot(word: u32) -> (Action, u32) {
    match decode(word) {
        None => (Action::Start, encode(1)),
        Some(LIMIT) => (Action::ReturnToLoader, encode(0)),
        Some(c) => (Action::Start, encode(c.saturating_add(1))),
    }
}
/// Gate that requires progress in consecutive slices.
pub struct HealthyGate {
    last: u32,
    good: u8,
}
impl HealthyGate {
    /// Start observing from the current pass count.
    #[must_use]
    pub const fn new(passes: u32) -> Self {
        Self {
            last: passes,
            good: 0,
        }
    }
    /// Call once per slice; return true after six consecutive slices with progress.
    /// A slice without progress restarts the count. Counter wrap is supported.
    pub fn slice(&mut self, passes: u32) -> bool {
        self.good = if passes == self.last {
            0
        } else {
            self.good.saturating_add(1).min(HEALTHY_SLICES)
        };
        self.last = passes;
        self.good == HEALTHY_SLICES
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_record_word_leads_to_the_right_boot_and_fault_action() {
        for count in 0u8..=255 {
            for complement in 0u8..=255 {
                let word = MAGIC << 16 | u32::from(count) << 8 | u32::from(complement);
                let expected = if complement == !count && count <= LIMIT {
                    Some(count)
                } else {
                    None
                };
                assert_eq!(decode(word), expected);
                assert_eq!(
                    after_fault(word),
                    if expected.is_some() {
                        AfterFault::Reset
                    } else {
                        AfterFault::Halt
                    }
                );
                let mut record = word;
                for attempt in 0..=LIMIT {
                    let (action, next) = on_boot(record);
                    if action == Action::ReturnToLoader {
                        break;
                    }
                    assert!(attempt < LIMIT);
                    assert_eq!(after_fault(next), AfterFault::Reset);
                    record = next;
                }
            }
        }
        for word in [
            0,
            u32::MAX,
            encode(LIMIT + 1),
            encode(255),
            encode(2) ^ 1,
            encode(1) ^ 0x10000,
        ] {
            assert_eq!(after_fault(word), AfterFault::Halt);
            assert_eq!(on_boot(word), (Action::Start, encode(1)));
        }
        for c in 0..LIMIT {
            assert_eq!(on_boot(encode(c)), (Action::Start, encode(c + 1)));
        }
        assert_eq!(on_boot(encode(LIMIT)), (Action::ReturnToLoader, encode(0)));
    }
    #[test]
    fn the_third_late_stop_is_the_last() {
        let mut count = 0;
        for n in 1..=LATE_LIMIT {
            let late = on_late_stop(count, true, true);
            assert_eq!((late.count, late.halt), (n, n == LATE_LIMIT));
            count = late.count;
        }
        // A failed start has a count of its own, and a wanted reset is no stop.
        for (healthy, stopped) in [(false, true), (true, false), (false, false)] {
            let late = on_late_stop(2, healthy, stopped);
            assert_eq!((late.count, late.halt), (2, false));
        }
    }
    #[test]
    fn only_a_run_that_ended_by_itself_stopped() {
        for why in 0..=5 {
            assert_eq!(stopped(false, why), (1..=3).contains(&why), "{why}");
            assert_eq!(stopped(true, why), why != why::HAND_OVER, "{why}");
        }
    }

    #[test]
    fn a_kept_byte_needs_its_own_tag_and_its_complement() {
        for value in 0..=255 {
            assert_eq!(untagged(7, tagged(7, value)), Some(value));
            assert_eq!(untagged(8, tagged(7, value)), None);
            assert_eq!(untagged(7, tagged(7, value) ^ 1), None);
        }
    }
    #[test]
    fn a_start_is_healthy_only_after_progress_without_a_gap() {
        let mut gate = HealthyGate::new(0);
        for _ in 0..10 {
            assert!(!gate.slice(0));
        }
        for i in 1..HEALTHY_SLICES {
            assert!(!gate.slice(u32::from(i)));
        }
        assert!(gate.slice(u32::from(HEALTHY_SLICES)));
        let mut gate = HealthyGate::new(0);
        for i in 1..=3 {
            assert!(!gate.slice(i));
        }
        assert!(!gate.slice(3));
        for i in 4..9 {
            assert!(!gate.slice(i));
        }
        assert!(gate.slice(9));
        let mut gate = HealthyGate::new(u32::MAX - 2);
        for i in 0..HEALTHY_SLICES {
            assert_eq!(
                gate.slice((u32::MAX - 2).wrapping_add(u32::from(i) + 1)),
                i + 1 == HEALTHY_SLICES
            );
        }
    }
}
