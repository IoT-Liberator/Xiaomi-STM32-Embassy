//! Measurement timestamps at the driver and runtime freshness boundary.
use core::num::NonZeroU32;
use drv_pms::{Driver, Kind, LengthCheck, Reading, encode};
use purifier_core::{Instant, Pm25Tracker};

#[test]
fn a_frame_is_stamped_when_its_last_byte_comes() {
    let a = encode(Reading::new(Kind::H42, 75));
    let b = encode(Reading::new(Kind::H43, 50));
    let mut rx = Driver::new(LengthCheck::LowByte, None);
    for &byte in &a[..4] {
        assert_eq!(rx.push(0, byte), None);
    }
    let first = a[4..].iter().find_map(|&byte| rx.push(33, byte)).unwrap();
    assert!(first.first && !first.identify);
    let second = b.into_iter().find_map(|byte| rx.push(40, byte)).unwrap();
    assert!(!second.first && !second.identify);
    assert_eq!(second.at_ms, 40);
    assert_eq!(second.raw.pm25(), 50);
    let mut ages = Pm25Tracker::new(NonZeroU32::new(10).unwrap());
    ages.update(Instant::from_millis(first.at_ms), first.raw.reported_pm25());
    assert_eq!(ages.current(Instant::from_millis(42)), Some(47));
    assert_eq!(ages.current(Instant::from_millis(43)), None);
}
