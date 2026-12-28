//! Air quality indicator: PM2.5 band and which of the three AQI LEDs it lights.
//!
//! Stock behaviour: six PM2.5 bands split by five limits (upper bound inclusive); bands 0-1 light
//! the first LED, 2-3 the second and 4-5 the third. LED brightness follows the display
//! brightness: 10 % duty when bright, 3 % when dim, off when the display is off.

/// Concentration boundaries in µg/m³ for the four-segment OLED bar.
pub const DISPLAY_PM_EDGES: [u16; 3] = [35, 75, 150];

/// Shared inclusive bands for the AQI lamps and the default Auto anchors.
pub const AIR_QUALITY_PM25_LIMITS: [u16; 5] = [20, 35, 55, 100, 150];

/// Default limits of the writable v17 MIIO reporting table.
pub const MB3_PM25_LIMITS: [u16; 5] = [35, 75, 115, 150, 250];

/// The original 3H MIIO thresholds. EEPROM supplies the second
/// limit from 36 through 114 µg/m³, including both endpoints.
#[must_use]
pub fn mb3_pm25_limits(threshold_good_h: Option<u32>) -> [u16; 5] {
    let mut limits = MB3_PM25_LIMITS;
    if let Some(raw) = threshold_good_h.filter(|v| (36..=114).contains(v))
        && let (Some(slot), Ok(value)) = (limits.get_mut(1), u16::try_from(raw))
    {
        *slot = value;
    }
    limits
}

/// PM2.5 band 0..=5 for a reading, given the five band limits (upper bound inclusive).
#[must_use]
pub fn band(pm25: u16, limits: [u16; 5]) -> u8 {
    let above = limits.iter().filter(|&&limit| pm25 > limit).count();
    u8::try_from(above).unwrap_or(5)
}

/// The red AQI LED (LED 0 is green, 1 orange).
pub const RED: u8 = 2;

/// The AQI LED (0, 1 or 2) a band lights.
#[must_use]
pub const fn led(band: u8) -> u8 {
    match band {
        0 | 1 => 0,
        2 | 3 => 1,
        _ => 2,
    }
}

/// LED duty cycle in percent for a settings brightness (2 bright, 1 dim, 0 off).
#[must_use]
pub const fn duty_percent(brightness: u8) -> u8 {
    match brightness {
        0 => 0,
        1 => 3,
        _ => 10,
    }
}

/// LED thresholds when a host customizes either curve: three bands.
pub const LED_THRESHOLDS: [u16; 2] = [DISPLAY_PM_EDGES[1], DISPLAY_PM_EDGES[2]];
/// Falling hysteresis in µg/m³.
pub const HYSTERESIS: u16 = 3;

/// Band with hysteresis over `N` rising thresholds. A band is entered when `v ≥ T` and left
/// downwards only when `v < T − 3`. With no input (start-up, or a silent sensor) there is no
/// band, and the next input sets the band without hysteresis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bands<const N: usize> {
    thresholds: [u16; N],
    band: Option<u8>,
}

impl<const N: usize> Bands<N> {
    /// No band yet.
    #[must_use]
    pub const fn new(thresholds: [u16; N]) -> Self {
        Self {
            thresholds,
            band: None,
        }
    }

    /// Update with `v` in tenths of µg/m³, or `None` for no input; returns the band, 0..=N.
    pub fn update(&mut self, v_x10: Option<u16>) -> Option<u8> {
        let Some(v) = v_x10.map(u32::from) else {
            self.band = None;
            return None;
        };
        let plain = self
            .thresholds
            .iter()
            .filter(|&&t| v >= u32::from(t).saturating_mul(10))
            .count();
        let band = match self.band.map(usize::from) {
            Some(current) if plain < current => {
                // Fall only below each threshold minus the hysteresis.
                self.thresholds
                    .iter()
                    .take(current)
                    .filter(|&&t| v >= u32::from(t.saturating_sub(HYSTERESIS)).saturating_mul(10))
                    .count()
            }
            _ => plain,
        };
        self.band = u8::try_from(band).ok();
        self.band
    }

    /// Current band.
    #[must_use]
    pub const fn band(&self) -> Option<u8> {
        self.band
    }
}

/// The value the LED and the bar follow, in tenths of µg/m³: the mean when valid; while
/// warming up (fewer than the minimum entries, sensor alive) the current reading; nothing while
/// the sensor is silent.
#[must_use]
pub fn indicator_input(mean: &crate::mean::Pm25Mean, now_ms: u64) -> Option<u16> {
    mean.mean_x10(now_ms)
        .or_else(|| mean.current(now_ms).map(|v| v.saturating_mul(10)))
}

#[cfg(test)]
mod tests {
    use super::*;
    const STOCK: [u16; 5] = [35, 75, 115, 150, 250];

    #[test]
    fn only_a_valid_eeprom_limit_replaces_the_default_second_mb3_band() {
        for (raw, expected) in [
            (None, 75),
            (Some(35), 75),
            (Some(36), 36),
            (Some(114), 114),
            (Some(115), 75),
        ] {
            assert_eq!(mb3_pm25_limits(raw), [35, expected, 115, 150, 250]);
        }
    }

    #[test]
    fn bands_follow_the_stock_limits() {
        let cases = [
            (0, 0),
            (35, 0),
            (36, 1),
            (75, 1),
            (76, 2),
            (115, 2),
            (116, 3),
            (150, 3),
            (151, 4),
            (250, 4),
            (251, 5),
            (u16::MAX, 5),
        ];
        for (pm, b) in cases {
            assert_eq!(band(pm, STOCK), b, "pm {pm}");
        }
    }

    #[test]
    fn each_led_serves_two_bands() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(led), [0, 0, 1, 1, 2, 2]);
    }

    #[test]
    fn the_light_is_off_dim_or_bright_with_the_display() {
        assert_eq!([0, 1, 2].map(duty_percent), [0, 3, 10]);
    }
}
