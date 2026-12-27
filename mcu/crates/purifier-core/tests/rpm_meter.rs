//! The motor speed from the tachometer pulses of a second.
use purifier_core::RpmMeter;

#[test]
fn the_speed_is_counted_over_one_second() {
    let mut meter = RpmMeter::new(2);
    assert_eq!(meter.add(0, 0), None);
    let mut out = None;
    for t in (100..=1_000).step_by(100) {
        out = meter.add(t, 5);
    }
    // 50 pulses in 1 s at 2 a revolution: 1500 rpm.
    assert_eq!(out, Some(1_500));
}
