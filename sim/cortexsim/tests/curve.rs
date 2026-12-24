//! The curves over service 91 (91:30-91:33).

mod common;
use common::*;

/// The state is readable. Writes are refused while the curve is not in use.
#[test]
fn the_curve_state_is_readable_and_writes_are_refused() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    s.host_run(FIRST_START_MS);
    let caps: u32 = s.host_get(91, 2).parse().unwrap();
    assert_eq!(caps & 2, 0, "curve: capability bit 2");
    let curve = s.host_get(91, 30);
    let fields: Vec<_> = curve.trim_matches('"').split(',').collect();
    assert_eq!(fields.len(), 16, "curve: 91:30 is not 16 fields: {curve}");
    assert_eq!(s.host_set(91, 31, "\"0,3,120,5,4\""), -4003, "curve: a write was accepted");
}
