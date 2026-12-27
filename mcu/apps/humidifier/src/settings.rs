//! Compact settings for a simulated restart. The caller handles the record's
//! model, version and integrity. A zero final word is the original format.

use crate::{Humidifier, properties::Property};

// One bit per encoded byte, independent of the current preference value.
const TARGET: u8 = 1;
const BRIGHTNESS: u8 = 1 << 1;
const DRY: u8 = 1 << 2;
const ALARM: u8 = 1 << 3;
const POWER_TIME: u8 = 0xf0;

// Previously the last four bytes had to be zero. Mark a nonzero checkpoint
// explicitly so untagged garbage in a legacy record still fails validation.
const CHECKPOINT: u32 = 1 << 31;

impl Humidifier {
    pub(crate) fn numeric_settings_mask(&self, siid: u16, piid: u16) -> u8 {
        match Property::at(siid, piid) {
            Some(Property::On) if !self.on => POWER_TIME,
            Some(Property::TargetHumidity) => TARGET,
            Some(Property::Brightness) => BRIGHTNESS,
            Some(Property::Dry) => DRY,
            Some(Property::Alarm) => ALARM,
            _ => 0,
        }
    }

    /// Encode preferences that survived the CA4 software I²C simulation.
    /// A snapshot of a running appliance never requests power at boot.
    pub fn settings(&self) -> [u8; 8] {
        let seconds = self.power_time.checkpoint() as u32;
        let mut bytes = [
            self.target_humidity,
            self.brightness,
            u8::from(self.dry_enabled),
            u8::from(self.alarm_enabled),
            0,
            0,
            0,
            0,
        ];
        if seconds != 0 {
            bytes[4..].copy_from_slice(&(CHECKPOINT | seconds).to_le_bytes());
        }
        bytes
    }

    /// Import a validated cold start after a boot without storage. Keep
    /// preferences explicitly set this session, even when equal to defaults.
    /// Power, manual operation, controls lock and sensor values stay live.
    pub fn restore_untouched(&mut self, saved: &Self, touched: u8) {
        // The current boot contributes its own ticks, including offline stops.
        self.power_time.previous = saved.power_time.checkpoint();
        if touched & TARGET == 0 {
            self.target_humidity = saved.target_humidity;
        }
        if touched & BRIGHTNESS == 0 {
            self.brightness = saved.brightness;
        }
        if touched & DRY == 0 {
            self.dry_enabled = saved.dry_enabled;
        }
        if touched & ALARM == 0 {
            self.alarm_enabled = saved.alarm_enabled;
        }
    }

    /// Recreate the initial off state with the saved preferences. Manual
    /// operation, cleaning, controls lock and sensor values are session state.
    /// Reject the whole record before changing any field if it is invalid.
    pub fn restore_settings(&mut self, data: [u8; 8]) -> bool {
        let [
            target_humidity @ 30..=80,
            brightness @ 0..=2,
            dry @ 0..=1,
            alarm @ 0..=1,
            time @ ..,
        ] = data
        else {
            return false;
        };
        let word = u32::from_le_bytes(time);
        if word != 0 && word <= CHECKPOINT {
            return false;
        }
        *self = Self {
            target_humidity,
            brightness,
            dry_enabled: dry == 1,
            alarm_enabled: alarm == 1,
            revision: self.revision,
            ..Self::default()
        };
        self.power_time.previous = (word & !CHECKPOINT) as i32;
        true
    }
}
