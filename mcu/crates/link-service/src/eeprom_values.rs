//! Original settings (v17) that live in the EEPROM and are served on MIIO: per-mode motor speeds,
//! filter lifetime, AQI "good" threshold, country, temperature unit and the statistics
//! (`docs/MIIO_PARITY.md`). The application loads them from a recognised EEPROM
//! image, [`crate::HostLink`] changes them on a MIIO `set_properties`, and the application writes
//! the changes back and applies the speeds.

pub use miio_device::profile::ranges::{FILTER_MAX_H, SPEED_RPM};
use purifier_core::indicator::MB3_PM25_LIMITS;
pub use purifier_profiles::{MB3_CADR as CADR, MB3_FAVORITE_RPM as FAVORITE_RPM};
/// Position of [`EepromValues::speeds`] entries: 10:1 … 10:7.
pub const SPEED_FAVORITE: usize = 6;

/// The EEPROM-backed values, as v17 keeps them in its configuration block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EepromValues {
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
    /// MIIO 15:8, hardware version.
    pub hw_version: i32,
    /// MIIO 15:9, climate I²C outages.
    pub i2c_errors: u32,
    /// MIIO 12:1, seconds.
    pub use_time_s: u32,
    /// MIIO 13:1.
    pub purify_volume: u32,
    /// Sum of the AQI samples; 13:2 is the sum over [`EepromValues::aqi_samples`].
    pub aqi_sum: u32,
    /// MIIO 13:3.
    pub aqi_samples: u32,
}

fn accepted_speed_rpm(raw: u32) -> Option<u16> {
    let rpm = u16::try_from(raw).ok()?;
    SPEED_RPM.contains(&i32::from(rpm)).then_some(rpm)
}

impl EepromValues {
    /// Factory GET defaults for erased words in a recognized image. Apply to a
    /// copy only. Neither the speed controller nor persistence consumes it.
    pub(crate) fn for_radio(mut self) -> Self {
        let defaults = Self::speeds_from(
            purifier_profiles::MB3.auto_rpm.map(u32::from),
            FAVORITE_RPM[14],
        );
        for (speed, default) in self.speeds.iter_mut().zip(defaults) {
            if *speed == u32::MAX {
                *speed = default;
            }
        }
        if self.filter_max_h == u32::MAX {
            self.filter_max_h = u32::from(purifier_core::filter::FilterAccount::LIFE_DEFAULT_HOURS);
        }
        if self.temp_unit == -1 {
            self.temp_unit = 0;
        }
        self
    }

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

    /// The active Favorite request is bounded by the drive envelope. The
    /// v17 record retains the exact nominal RPM for GET and persistence.
    #[must_use]
    pub fn favorite_demand(&self) -> Option<purifier_core::profile::Rpm> {
        accepted_speed_rpm(self.favorite_rpm())
            .and_then(purifier_profiles::calibration::calibrated_favorite)
    }

    /// The complete nominal RPM table, only when every entry is accepted.
    #[must_use]
    pub fn calibration_level_rpm(&self) -> Option<[u16; 6]> {
        let mut rpm = [0; 6];
        for (dst, raw) in rpm.iter_mut().zip(self.level_speeds()) {
            *dst = accepted_speed_rpm(raw)?;
        }
        Some(rpm)
    }

    /// MIIO 10:10: the favorite speed's place in [`FAVORITE_RPM`], 15 when it is not there.
    #[must_use]
    pub fn favorite_index(&self) -> u8 {
        favorite_index(self.favorite_rpm()).unwrap_or(15)
    }

    /// AQI band limits with this unit's "good" threshold.
    #[must_use]
    pub fn bands(&self) -> [u16; 5] {
        let [a, _, c, d, e] = MB3_PM25_LIMITS;
        [a, u16::try_from(self.aqi_good).unwrap_or(u16::MAX), c, d, e]
    }

    /// Whether `value` is a "good" threshold v17 accepts: strictly between the first and the
    /// third band limit.
    #[must_use]
    pub fn aqi_good_ok(value: i32) -> bool {
        miio_device::profile::ranges::aqi_good_range(MB3_PM25_LIMITS).contains(&value)
    }

    /// Estimate whole cubic metres, including speeds between favorite levels.
    #[must_use]
    pub fn volume_for(seconds: u32, rpm: u32) -> u32 {
        u16::try_from(rpm).map_or(0, |rpm| purifier_profiles::MB3.volume_at(seconds, rpm))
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
    fn speeds_are_kept_in_the_order_of_their_properties() {
        let level = [390, 770, 1300, 1600, 1900, 2150];
        let speeds = EepromValues::speeds_from(level, 2150);
        assert_eq!(speeds, [2150, 1900, 1600, 1300, 770, 390, 2150]);
        let mut values = EepromValues {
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
        assert_eq!(values.level_speeds(), level);
        assert_eq!(values.favorite_index(), 14);
        assert_eq!(favorite_index(1000), None);

        values.speeds = EepromValues::speeds_from([300, 771, 1301, 1600, 1900, 2200], 2151);
        assert_eq!(
            values.calibration_level_rpm(),
            Some([300, 771, 1301, 1600, 1900, 2200])
        );
        assert_eq!(values.favorite_demand().map(|rpm| rpm.get()), Some(2151));
        assert_eq!(values.favorite_rpm(), 2151);
        values.speeds = EepromValues::speeds_from([299, 771, 1301, 1600, 1900, 2200], u32::MAX);
        assert_eq!(values.calibration_level_rpm(), None);
        assert_eq!(values.favorite_demand(), None);
        assert_eq!(values.favorite_rpm(), u32::MAX);
    }

    #[test]
    fn volume_includes_continuous_auto_speeds() {
        assert_eq!(EepromValues::volume_for(300, 2150), 33);
        // Between 770 RPM (108 m³/h) and 1200 RPM (185 m³/h).
        assert_eq!(EepromValues::volume_for(300, 1000), 12);
        // At PM2.5 = 60 the default target is 408 Hz, between 1600 and 1700 RPM.
        assert_eq!(EepromValues::volume_for(300, 1632), 24);
        assert_eq!(EepromValues::volume_for(300, 0), 0);
    }

    #[test]
    fn the_good_limit_lies_strictly_between_its_neighbours() {
        assert!(EepromValues::aqi_good_ok(36) && EepromValues::aqi_good_ok(114));
        assert!(!EepromValues::aqi_good_ok(35) && !EepromValues::aqi_good_ok(115));
    }

    #[test]
    fn a_band_begins_above_its_lower_limit() {
        assert_eq!(aqi_band(35, MB3_PM25_LIMITS), 0);
        assert_eq!(aqi_band(36, MB3_PM25_LIMITS), 1);
        assert_eq!(aqi_band(251, MB3_PM25_LIMITS), 5);
    }
}
