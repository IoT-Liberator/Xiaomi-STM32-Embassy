//! All understood fields as one plain value.

use crate::value::{
    AppExtra, AqiSamples, AqiSum, AqiThreshold, BeepState, ChildLock, Country, FilterMaxTime,
    FilterUse, I2cRecoveries, LedLevel, LedState, Marker, Mode, Opaque16, PurifyVolume, RunState,
    Speed, StoredVersion, UseTime,
};
use crate::{Image, fields};

macro_rules! record {
    ($($(#[$doc:meta])* $name:ident: $ty:ty = $field:ident;)+) => {
        /// Every field we understand, decoded. Fields own pairwise disjoint byte ranges, so
        /// `image.write(&image.read())` never changes an image. Alias fields
        /// ([`fields::DATA_RESET`], [`fields::SUBMODE`]) are reachable through [`Image::get`] only.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Record {
            $($(#[$doc])* pub $name: $ty,)+
            /// Speed set-points of the six fan levels.
            pub level_speed: [Speed; 6],
        }

        impl Image {
            /// Decodes every understood field.
            #[must_use]
            pub fn read(&self) -> Record {
                Record {
                    $($name: self.get(fields::$field),)+
                    level_speed: fields::LEVEL_SPEED.map(|f| self.get(f)),
                }
            }

            /// Encodes every field of `record`. Bytes outside those fields are not touched.
            pub fn write(&mut self, record: &Record) {
                $(self.set(fields::$field, &record.$name);)+
                for (field, speed) in fields::LEVEL_SPEED.iter().zip(&record.level_speed) {
                    self.set(*field, speed);
                }
            }
        }

        #[cfg(test)]
        const RECORD_FIELDS: &[fields::FieldInfo] = &[$(fields::$field.info(),)+];
    };
}

record! {
    /// Model marker.
    marker: Marker = MARKER;
    /// Saved mode.
    mode: Mode = MODE;
    /// Use-time counter.
    use_time: UseTime = USE_TIME;
    /// App-extra word.
    app_extra: AppExtra = APP_EXTRA;
    /// Brightness level.
    led_level: LedLevel = LED_LEVEL;
    /// I2C recovery counter.
    i2c_recoveries: I2cRecoveries = I2C_RECOVERIES;
    /// Saved run state.
    run_state: RunState = RUN_STATE;
    /// Stored firmware version.
    stored_version: StoredVersion = STORED_VERSION;
    /// Child lock.
    child_lock: ChildLock = CHILD_LOCK;
    /// Country code.
    country: Country = COUNTRY;
    /// AQI threshold.
    aqi_threshold_good_h: AqiThreshold = AQI_THRESHOLD_GOOD_H;
    /// Saved LED state.
    led_state: LedState = LED_STATE;
    /// Favourite-mode speed set-point.
    favorite_speed: Speed = FAVORITE_SPEED;
    /// Weighted filter-use aggregate.
    filter_use: FilterUse = FILTER_USE;
    /// Purified-volume counter.
    purify_volume: PurifyVolume = PURIFY_VOLUME;
    /// Average-AQI running sum.
    aqi_sum: AqiSum = AQI_SUM;
    /// Average-AQI sample count.
    aqi_samples: AqiSamples = AQI_SAMPLES;
    /// Configured filter life.
    filter_max_time: FilterMaxTime = FILTER_MAX_TIME;
    /// First opaque string half; also holds the aliased words.
    cola0: Opaque16 = COLA0;
    /// Second opaque string half.
    cola1: Opaque16 = COLA1;
    /// Beep state.
    beep_state: BeepState = BEEP_STATE;
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;

    #[test]
    fn record_holds_exactly_the_record_owned_fields() {
        let speeds = fields::LEVEL_SPEED.map(|f| f.info());
        let mut in_record: std::vec::Vec<_> = RECORD_FIELDS
            .iter()
            .chain(&speeds)
            .map(|f| f.address)
            .collect();
        let mut owned: std::vec::Vec<_> = fields::ALL
            .iter()
            .filter(|f| f.record_owned)
            .map(|f| f.address)
            .collect();
        in_record.sort_unstable();
        owned.sort_unstable();
        assert_eq!(in_record, owned);
    }
}
