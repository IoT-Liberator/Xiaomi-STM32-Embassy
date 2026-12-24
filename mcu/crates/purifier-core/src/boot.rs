//! Boot attempts counted in a RAM word that survives a reset, and what a fault
//! does with them. Where the word lies is the board's business.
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
/// Action after stopping the fan. A counted, unmarked start resets; a healthy mark or
/// invalid record halts because the start's state cannot be established.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterFault {
    /// Request a system reset before the healthy mark.
    Reset,
    /// Halt until power cycle.
    Halt,
}
/// Decide from the retained boot record.
#[must_use]
pub const fn after_fault(word: u32) -> AfterFault {
    match decode(word) {
        Some(c) if c > 0 && c <= LIMIT => AfterFault::Reset,
        _ => AfterFault::Halt,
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
    fn record_and_decisions() {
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
                    if expected.is_some_and(|c| c > 0) {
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
    fn gate_requires_consecutive_progress_and_handles_wrap() {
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
