//! Compact settings for a simulated restart. The caller handles the record's
//! model, version and integrity. The reserved bytes must be zero.

use crate::{Humidifier, properties::Property};

// One bit per encoded byte, independent of the current preference value.
const TARGET: u8 = 1;
const BRIGHTNESS: u8 = 1 << 1;
const DRY: u8 = 1 << 2;
const ALARM: u8 = 1 << 3;

impl Humidifier {
    pub(crate) fn numeric_settings_mask(&self, siid: u16, piid: u16) -> u8 {
        match Property::at(siid, piid) {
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
        [
            self.target_humidity,
            self.brightness,
            u8::from(self.dry_enabled),
            u8::from(self.alarm_enabled),
            0,
            0,
            0,
            0,
        ]
    }

    /// Import a validated cold start after a boot without storage. Keep
    /// preferences explicitly set this session, even when equal to defaults.
    /// Power, manual operation, controls lock and sensor values stay live.
    pub fn restore_untouched(&mut self, saved: &Self, touched: u8) {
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
            0,
            0,
            0,
            0,
        ] = data
        else {
            return false;
        };
        *self = Self {
            target_humidity,
            brightness,
            dry_enabled: dry == 1,
            alarm_enabled: alarm == 1,
            ..Self::default()
        };
        true
    }
}
