//! Door qualification properties.

use core::num::NonZeroU32;
use proptest::prelude::*;
use purifier_core::{Door, Instant, door::DoorFilter};

fn filter() -> DoorFilter {
    DoorFilter::new(NonZeroU32::new(50).unwrap(), NonZeroU32::new(20).unwrap())
}

#[test]
fn the_door_counts_as_closed_only_after_samples_without_a_gap() {
    let mut f = filter();
    let at = Instant::from_millis;
    assert_eq!(f.sample(at(0), false), Door::Unknown);
    assert_eq!(f.sample(at(20), false), Door::Unknown);
    assert_eq!(f.sample(at(40), false), Door::Unknown);
    assert_eq!(f.sample(at(50), false), Door::Closed);
    assert_eq!(f.sample(at(51), true), Door::Open);
    assert_eq!(f.sample(at(52), false), Door::Unknown);
    assert_eq!(f.sample(at(73), false), Door::Unknown); // gap of 21 restarts
    assert_eq!(f.sample(at(93), false), Door::Unknown);
    assert_eq!(f.sample(at(40), false), Door::Unknown); // backwards restarts
    assert_eq!(f.sample(at(60), false), Door::Unknown);
    assert_eq!(f.sample(at(80), false), Door::Unknown);
    assert_eq!(f.sample(at(90), false), Door::Closed);
    assert_eq!(f.sample(at(111), false), Door::Unknown); // gap after qualification
}

proptest! {
    #[test]
    fn any_closed_report_follows_a_long_enough_row_of_closed_samples(
        samples in prop::collection::vec((-25i16..35, any::<bool>()), 0..200)
    ) {
        let mut filter = filter();
        let mut now = 100u64;
        let mut span: Vec<u64> = Vec::new();
        for (delta, open) in samples {
            now = now.saturating_add_signed(i64::from(delta));
            if span.last().is_some_and(|last| now < *last || now.saturating_sub(*last) > 20) {
                span.clear();
            }
            let result = filter.sample(Instant::from_millis(now), open);
            if open {
                span.clear();
                prop_assert_eq!(result, Door::Open);
            } else {
                span.push(now);
                if result == Door::Closed {
                    prop_assert!(span.len() >= 2);
                    let first = *span.first().unwrap();
                    prop_assert!(now - first >= 50);
                    prop_assert!(span.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] <= 20));
                }
            }
        }
    }
}
