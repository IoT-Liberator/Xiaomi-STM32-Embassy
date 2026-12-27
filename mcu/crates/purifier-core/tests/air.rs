//! How long a reading counts.
use core::num::NonZeroU32;
use proptest::prelude::*;
use purifier_core::{Instant, Pm25Tracker};
fn at(ms: u64) -> Instant {
    Instant::from_millis(ms)
}
#[test]
fn a_reading_expires_exactly_at_its_limit() {
    let mut t = Pm25Tracker::new(NonZeroU32::new(100).unwrap());
    assert_eq!(t.current(at(0)), None);
    t.update(at(1000), 42);
    assert_eq!(t.current(at(999)), Some(42));
    assert_eq!(t.current(at(1099)), Some(42));
    assert_eq!(t.current(at(1100)), None);
    assert_eq!(t.current(at(1200)), None);
    t.update(at(1200), 7);
    assert_eq!(t.current(at(1200)), Some(7));
    assert_eq!(t.stale_at(), Some(at(1300)));
    t.update(at(u64::MAX - 10), 3);
    assert_eq!(t.stale_at(), Some(at(u64::MAX)));
    assert_eq!(t.current(at(u64::MAX)), Some(3));
}

proptest! {
    #[test]
    fn a_reading_is_current_until_stale_at(
        at_ms in 0u64..(u64::MAX - u64::from(u32::MAX)),
        now in any::<u64>(),
        limit in 1u32..,
    ) {
        let mut t = Pm25Tracker::new(NonZeroU32::new(limit).unwrap());
        t.update(at(at_ms), 1);
        prop_assert_eq!(t.current(at(now)).is_some(), at(now) < t.stale_at().unwrap());
    }
}

#[test]
fn next_change_is_the_expiry_and_none_after_it() {
    let mut t = Pm25Tracker::new(NonZeroU32::new(100).unwrap());
    assert_eq!(t.next_change(at(0)), Some(at(100)));
    assert_eq!(t.next_change(at(99)), Some(at(100)));
    assert_eq!(t.next_change(at(100)), None);
    t.update(at(200), 10);
    assert_eq!(t.next_change(at(200)), Some(at(300)));
    assert_eq!(t.next_change(at(299)), Some(at(300)));
    assert_eq!(t.next_change(at(300)), None);
}

#[test]
fn next_change_is_never_in_the_past_at_the_end_of_time() {
    let mut t = Pm25Tracker::new(NonZeroU32::new(100).unwrap());
    t.update(at(u64::MAX - 10), 10);
    assert_eq!(t.next_change(at(u64::MAX - 5)), Some(at(u64::MAX)));
    // Still current at the saturated instant: no deadline rather than one that has already passed.
    assert_eq!(t.current(at(u64::MAX)), Some(10));
    assert_eq!(t.next_change(at(u64::MAX)), None);
}

#[test]
fn a_pair_of_values_expires_together() {
    let mut tracker = purifier_core::Fresh::new(NonZeroU32::new(100).unwrap());
    tracker.update(at(10), (-45i16, 500u16));
    assert_eq!(tracker.current(at(109)), Some((-45, 500)));
    assert_eq!(tracker.current(at(110)), None);
}
