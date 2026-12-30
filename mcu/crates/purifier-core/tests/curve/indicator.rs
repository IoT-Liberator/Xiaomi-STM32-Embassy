//! The bands of the air-quality light while the curve runs.
use super::filled;
use purifier_core::indicator::{
    Bands, LED_THRESHOLDS, MB3_PM25_LIMITS, indicator_input, mb3_pm25_limits,
};
use purifier_core::mean::Pm25Mean;

#[test]
fn bands_rise_at_the_threshold_and_fall_three_below() {
    let mut led = Bands::new(LED_THRESHOLDS);
    assert_eq!(led.update(Some(740)), Some(0));
    assert_eq!(led.update(Some(750)), Some(1));
    assert_eq!(led.update(Some(720)), Some(1), "v = T − 3 stays above");
    assert_eq!(led.update(Some(719)), Some(0));
    assert_eq!(led.update(Some(1_500)), Some(2));
    assert_eq!(led.update(Some(1_471)), Some(2));
    assert_eq!(led.update(Some(1_469)), Some(1));
    assert_eq!(led.update(Some(1_600)), Some(2));
    // Silence: no band; the next value sets the band without hysteresis.
    assert_eq!(led.update(None), None);
    assert_eq!(led.update(Some(730)), Some(0));
}

#[test]
fn the_light_follows_the_reading_until_there_is_a_mean_and_goes_out_in_silence() {
    let mut m = Pm25Mean::new();
    assert_eq!(indicator_input(&m, 0), None, "before the first reading");
    m.reading(0, 80);
    m.tick(0);
    assert_eq!(
        indicator_input(&m, 0),
        Some(800),
        "warming up: the current reading"
    );
    assert_eq!(indicator_input(&m, 5_000), None, "silent");
    let (m, now) = filled(40, 30);
    assert_eq!(indicator_input(&m, now - 1_000), Some(400), "the mean");
}

#[test]
fn stored_indicator_threshold_preserves_order_at_both_limits() {
    for invalid in [0, 35, 115, u32::MAX] {
        assert_eq!(mb3_pm25_limits(Some(invalid)), MB3_PM25_LIMITS);
    }
    for good in 36..=114 {
        let limits = mb3_pm25_limits(Some(good));
        assert_eq!(u32::from(limits[1]), good);
        assert!(limits.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
