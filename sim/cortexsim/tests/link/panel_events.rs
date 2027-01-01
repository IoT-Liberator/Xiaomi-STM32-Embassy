//! Replies from the companion to a local commissioning request. The
//! simulated host can acknowledge, refuse or lose an event independently.

use crate::harness::unit::{MiioLink, Unit};
use firmware_scenarios::miio::EventAnswer;

fn commission(answer: EventAnswer) -> Vec<u64> {
    let mut u = Unit::new(Default::default());
    u.on();
    u.host().event_answers.insert((91, 1), answer);
    let hold = if u.id == "mb3" {
        6000
    } else {
        u.panel().pair_ms + 500
    };
    let since = u.now_ms();
    u.hold_pair(hold);
    u.run(5000);
    assert!(u.host().lines_since("restore", since).is_empty());
    assert!(u.clock() > 0);
    assert_eq!(u.resets(), 0);
    u.host().events_since(91, 1, since)
}

#[test]
fn an_unanswered_pairing_request_has_three_spaced_attempts() {
    let attempts = commission(EventAnswer::None);
    assert_eq!(attempts.len(), 3, "{attempts:?}");
    assert!(
        attempts.windows(2).all(|pair| pair[1] - pair[0] >= 1000),
        "{attempts:?}"
    );
}

#[test]
fn a_refused_pairing_request_is_not_retried() {
    assert_eq!(commission(EventAnswer::Error).len(), 1);
}
