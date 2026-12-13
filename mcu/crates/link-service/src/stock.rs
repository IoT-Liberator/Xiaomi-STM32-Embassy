//! Stock v17 settings that live in the EEPROM and are served on MIIO: per-mode motor speeds,
//! filter lifetime, AQI "good" threshold, country, temperature unit and the statistics
//! (`docs/rust-rewrite/MIIO_PARITY.md`). The application loads them from a recognised EEPROM
//! image, [`crate::Front`] changes them on a MIIO `set_properties`, and the application writes
//! the changes back and applies the speeds.

/// The stock favorite speed list (v17 RAM `0x20000000`), rpm. MIIO 10:10 is a position in it.
pub const FAVORITE_RPM: [u32; 15] = [
    390, 660, 770, 1200, 1250, 1300, 1360, 1410, 1510, 1560, 1600, 1700, 1900, 1980, 2150,
];
/// Clean air delivery per favorite speed (v17 RAM `0x2000003C`): the purified volume grows by
/// `seconds × CADR / 3600` while the fan runs at that speed (`0x08018CFC`).
pub const CADR: [u32; 15] = [
    36, 49, 108, 185, 204, 209, 230, 251, 268, 282, 288, 319, 336, 376, 405,
];
/// Range a MIIO 10:x speed write accepts (v17 `0x08018514`), rpm.
pub const SPEED_RPM: core::ops::RangeInclusive<i32> = 300..=2200;
/// Range of MIIO 9:1, the filter lifetime in hours (v17 `0x08018B9C`).
pub const FILTER_MAX_H: core::ops::RangeInclusive<i32> = 2000..=6000;
/// Stock AQI band limits; the second is the per-unit "good" threshold (MIIO 13:6).
pub const STOCK_BANDS: [u16; 5] = [35, 75, 115, 150, 250];
/// Position of [`Stock::speeds`] entries: 10:1 … 10:7.
pub const SPEED_FAVORITE: usize = 6;

/// The EEPROM-backed values, as v17 keeps them in its configuration block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stock {
    /// MIIO 10:1–10:7, rpm. 10:1 … 10:6 are the EEPROM level speeds 5 … 0 (10:6 sleep, 10:5
    /// level 1, 10:3 level 2, 10:2 level 3; 10:4 and 10:1 the other Auto steps), 10:7 the
    /// favorite speed.
    pub speeds: [u32; 7],
    /// MIIO 9:1, hours.
    pub filter_max_h: u32,
    /// MIIO 13:6, the second AQI band limit.
    pub aqi_good: u32,
    /// MIIO 15:1.
    pub app_extra: i32,
    /// MIIO 15:11 (and 15:2).
    pub country: i32,
    /// MIIO 15:12: 0 Celsius, 1 Fahrenheit. Changed only while the country is 1.
    pub temp_unit: i32,
    /// MIIO 15:4: the two 16-byte cola fields.
    pub cola: [u8; 32],
    /// MIIO 15:8 (EEPROM slot `0x57`).
    pub hw_version: i32,
    /// MIIO 15:9 (EEPROM slot `0x74`).
    pub i2c_errors: u32,
    /// MIIO 12:1, seconds.
    pub use_time_s: u32,
    /// MIIO 13:1.
    pub purify_volume: u32,
    /// Sum of the AQI samples; 13:2 is the sum over [`Stock::aqi_samples`].
    pub aqi_sum: u32,
    /// MIIO 13:3.
    pub aqi_samples: u32,
}

impl Stock {
    /// The six EEPROM level speeds (`LEVEL_SPEED[0..6]`) from 10:6 down to 10:1.
    #[must_use]
    pub const fn level_speeds(&self) -> [u32; 6] {
        let s = self.speeds;
        [s[5], s[4], s[3], s[2], s[1], s[0]]
    }

    /// Speeds in MIIO order from the EEPROM level speeds and the favorite speed.
    #[must_use]
    pub const fn speeds_from(level: [u32; 6], favorite: u32) -> [u32; 7] {
        [
            level[5], level[4], level[3], level[2], level[1], level[0], favorite,
        ]
    }

    /// The favorite speed, rpm.
    #[must_use]
    pub const fn favorite_rpm(&self) -> u32 {
        self.speeds[SPEED_FAVORITE]
    }

    /// MIIO 10:10: the favorite speed's place in [`FAVORITE_RPM`], 15 when it is not there.
    #[must_use]
    pub fn favorite_index(&self) -> u8 {
        favorite_index(self.favorite_rpm()).unwrap_or(15)
    }

    /// AQI band limits with this unit's "good" threshold.
    #[must_use]
    pub fn bands(&self) -> [u16; 5] {
        let [a, _, c, d, e] = STOCK_BANDS;
        [a, u16::try_from(self.aqi_good).unwrap_or(u16::MAX), c, d, e]
    }

    /// Whether `value` is a "good" threshold v17 accepts: strictly between the first and the
    /// third band limit (`0x080180CC`).
    #[must_use]
    pub fn aqi_good_ok(value: i32) -> bool {
        let [low, _, high, ..] = STOCK_BANDS;
        value > i32::from(low) && value < i32::from(high)
    }

    /// Purified volume for `seconds` at `rpm` (v17 `0x08018CFC`): nothing at a speed that is
    /// not in the list.
    #[must_use]
    pub fn volume_for(seconds: u32, rpm: u32) -> u32 {
        favorite_index(rpm)
            .and_then(|i| CADR.get(usize::from(i)).copied())
            .map_or(0, |cadr| seconds.saturating_mul(cadr) / 3600)
    }
}

/// Place of `rpm` in [`FAVORITE_RPM`].
#[must_use]
pub fn favorite_index(rpm: u32) -> Option<u8> {
    FAVORITE_RPM
        .iter()
        .position(|&v| v == rpm)
        .and_then(|i| u8::try_from(i).ok())
}

/// The AQI band of a PM2.5 reading: how many limits it is above (0–5), as v17 enters a band
/// above its lower limit.
#[must_use]
pub fn aqi_band(pm25: u16, bands: [u16; 5]) -> u8 {
    let above = bands.iter().filter(|&&limit| pm25 > limit).count();
    u8::try_from(above).unwrap_or(5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_and_helpers() {
        let level = [390, 770, 1300, 1600, 1900, 2150];
        let speeds = Stock::speeds_from(level, 2150);
        assert_eq!(speeds, [2150, 1900, 1600, 1300, 770, 390, 2150]);
        let stock = Stock {
            speeds,
            filter_max_h: 3500,
            aqi_good: 75,
            app_extra: 0,
            country: 44,
            temp_unit: 0,
            cola: [0; 32],
            hw_version: 0,
            i2c_errors: 0,
            use_time_s: 0,
            purify_volume: 0,
            aqi_sum: 0,
            aqi_samples: 0,
        };
        assert_eq!(stock.level_speeds(), level);
        assert_eq!(stock.favorite_index(), 14);
        assert_eq!(favorite_index(1000), None);
        assert_eq!(Stock::volume_for(300, 2150), 33);
        assert_eq!(Stock::volume_for(300, 1000), 0);
        assert!(Stock::aqi_good_ok(36) && Stock::aqi_good_ok(114));
        assert!(!Stock::aqi_good_ok(35) && !Stock::aqi_good_ok(115));
        assert_eq!(aqi_band(35, STOCK_BANDS), 0);
        assert_eq!(aqi_band(36, STOCK_BANDS), 1);
        assert_eq!(aqi_band(251, STOCK_BANDS), 5);
    }
}
