//! The mean of PM2.5 over a minute: gaps, the least number of entries, the ring and rounding.
use super::filled;
use purifier_core::mean::{self, Pm25Mean};

#[test]
fn an_entry_needs_a_reading_younger_than_three_seconds() {
    let mut m = Pm25Mean::new();
    m.reading(0, 50);
    m.tick(2_999);
    assert_eq!(m.valid_entries(), 1);
    m.tick(3_000);
    assert_eq!(m.valid_entries(), 1, "a 3000 ms old reading is a gap");
}

#[test]
fn the_mean_needs_thirty_entries_and_a_live_sensor() {
    let (m, now) = filled(40, 29);
    assert_eq!(m.mean_x10(now - 1_000), None, "29 entries");
    let (mut m, now) = filled(40, 30);
    let last = now - mean::TICK_MS;
    assert_eq!(m.mean_x10(last + 4_999), Some(400));
    assert_eq!(
        m.mean_x10(last + 5_000),
        None,
        "latest valid reading 5000 ms old"
    );
    // A new reading brings it back at once.
    m.reading(last + 5_000, 40);
    assert_eq!(m.mean_x10(last + 5_000), Some(400));
}

#[test]
fn a_reading_above_1000_counts_as_1000() {
    let mut m = Pm25Mean::new();
    let mut now = 0;
    for _ in 0..mean::MIN_VALID {
        m.reading(now, 2_300);
        m.tick(now);
        now += mean::TICK_MS;
    }
    assert_eq!(m.valid_entries(), mean::MIN_VALID);
    assert!(m.sensor_alive(now));
    assert_eq!(m.current(now), Some(mean::VALID_MAX));
    assert_eq!(m.mean_x10(now), Some(mean::VALID_MAX * 10));
}

#[test]
fn the_ring_wraps_after_sixty_entries() {
    let (mut m, mut now) = filled(100, 60);
    assert_eq!(m.mean_x10(now - 1_000), Some(1_000));
    for _ in 0..60 {
        m.reading(now, 10);
        m.tick(now);
        now += mean::TICK_MS;
    }
    assert_eq!(m.valid_entries(), 60);
    assert_eq!(m.mean_x10(now - 1_000), Some(100));
}

#[test]
fn the_mean_holds_the_largest_sum_and_rounds_to_tenths() {
    let (m, now) = filled(1_000, 60);
    assert_eq!(m.mean_x10(now - 1_000), Some(10_000));
    // 30 × 10 + 1 × 11 = 311 over 31 → 100.32… → 100 tenths after rounding (1003.2 → 1003).
    let (mut m, now) = filled(10, 30);
    m.reading(now, 11);
    m.tick(now);
    // (311 × 10 + 15) / 31 = 100.8 → 100
    assert_eq!(m.mean_x10(now), Some(100));
    // Half up: values 1 and 2 → 1.5 → 15 tenths.
    let mut m = Pm25Mean::new();
    for (i, v) in [1u16, 2].iter().cycle().take(30).enumerate() {
        let t = i as u64 * 1_000;
        m.reading(t, *v);
        m.tick(t);
    }
    assert_eq!(m.mean_x10(29_000), Some(15));
}
