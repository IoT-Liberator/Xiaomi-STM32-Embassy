//! Original settings (v17) that live in the EEPROM and are served on MIIO: per-mode motor speeds,
//! filter lifetime, AQI "good" threshold, country, temperature unit and the statistics
//! (`docs/protocols/miio/properties.md`). The application loads them from a recognised EEPROM
//! image, [`crate::HostLink`] changes them on a MIIO `set_properties`, and the application writes
//! the changes back and applies the speeds.

pub use miio_device::profile::ranges::{FILTER_MAX_H, SPEED_RPM};

// Keep the independent wire and storage codecs in agreement at the adapter.
const _: () = {
    use purifier_core::FilterAccount;
    assert!(*FILTER_MAX_H.start() == FilterAccount::LIFE_MIN_HOURS as i32);
    assert!(*FILTER_MAX_H.end() == FilterAccount::LIFE_MAX_HOURS as i32);
};
use purifier_core::profile::SpeedProfile;
#[cfg(test)]
use purifier_profiles::Model;
use purifier_profiles::wire::Product;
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

/// A valid nominal speed in a v17 speed word, before motor limits.
#[must_use]
pub fn accepted_speed_rpm(raw: u32) -> Option<u16> {
    let rpm = u16::try_from(raw).ok()?;
    SPEED_RPM.contains(&i32::from(rpm)).then_some(rpm)
}

impl EepromValues {
    /// Apply the wear counter's lifetime rule to the raw EEPROM cell. Both
    /// the advertised maximum and writes in the current batch use this view.
    pub(crate) fn filter_lifetime_hours(&self) -> u32 {
        u32::from(purifier_core::FilterAccount::from_stored(0, self.filter_max_h).max_hours())
    }

    /// Factory GET defaults for erased words in a recognized image. Apply to a
    /// copy only. Neither the speed controller nor persistence consumes it.
    pub(crate) fn for_radio(mut self, profile: &SpeedProfile) -> Self {
        let defaults = Self::speeds_from(
            profile.auto_rpm.map(u32::from),
            profile.favorite_rpm.last().copied().unwrap_or(u32::MAX),
        );
        for (speed, default) in self.speeds.iter_mut().zip(defaults) {
            if *speed == u32::MAX {
                *speed = default;
            }
        }
        self.filter_max_h = self.filter_lifetime_hours();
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
    pub fn favorite_demand(&self, product: &Product) -> Option<purifier_core::profile::Rpm> {
        product.bounded_favorite(accepted_speed_rpm(self.favorite_rpm())?)
    }

    /// The complete nominal RPM table, only when every entry is accepted.
    #[must_use]
    pub fn calibration_level_rpm(levels: [u32; 6]) -> Option<[u16; 6]> {
        let mut rpm = [0; 6];
        for (dst, raw) in rpm.iter_mut().zip(levels) {
            *dst = accepted_speed_rpm(raw)?;
        }
        Some(rpm)
    }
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
        let product = purifier_profiles::wire::product(Model::Mb3.expect_buffered());
        assert_eq!(
            product.speeds.favorite_index(values.favorite_rpm()),
            Some(14)
        );
        assert_eq!(product.speeds.favorite_index(1000), None);

        values.speeds = EepromValues::speeds_from([300, 771, 1301, 1600, 1900, 2200], 2151);
        assert_eq!(
            EepromValues::calibration_level_rpm(values.level_speeds()),
            Some([300, 771, 1301, 1600, 1900, 2200])
        );
        assert_eq!(
            values.favorite_demand(product).map(|rpm| rpm.get()),
            Some(2151)
        );
        assert_eq!(values.favorite_rpm(), 2151);
        values.speeds = EepromValues::speeds_from([299, 771, 1301, 1600, 1900, 2200], u32::MAX);
        assert_eq!(
            EepromValues::calibration_level_rpm(values.level_speeds()),
            None
        );
        assert_eq!(values.favorite_demand(product), None);
        assert_eq!(values.favorite_rpm(), u32::MAX);

        let other = purifier_profiles::wire::product(Model::Vb4.expect_buffered());
        values.speeds.fill(u32::MAX);
        assert_eq!(
            values.for_radio(other.speeds).speeds,
            [1650, 1360, 1050, 900, 860, 490, 1650]
        );
        assert_eq!(values.speeds, [u32::MAX; 7]);
        values.speeds[SPEED_FAVORITE] = 2151;
        assert_eq!(
            values.favorite_demand(other).map(|rpm| rpm.get()),
            Some(1650)
        );
        assert_eq!(values.favorite_rpm(), 2151);
    }
}
