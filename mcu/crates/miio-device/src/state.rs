//! What the caller knows of the purifier at one moment, and which part of it is reported when it
//! changes. The caller fills a [`View`] for each [`crate::Device::poll_tx`].

use crate::{Service91, profile};

/// Properties the ESP32 map already reads. Unknown sensors stay `None` and are reported
/// with a nonzero status so the map does not cache a fabricated reading.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// Readings and controls of the Elite, 4, 4 Pro and Smartmi.
    pub product: profile::ProductData,
    /// Power, MIIO 2:2.
    pub power: bool,
    /// Mode 2:5. 0 auto, 1 sleep, 2 favorite, 3 manual.
    pub mode: u8,
    /// Preset level 2:4, in 1..=3.
    pub preset: u8,
    /// Favorite index 10:10, in 0..=14.
    pub favorite: u8,
    /// PM2.5 3:6, µg/m³.
    pub pm25: Option<u16>,
    /// 3:6 goes out up to 1000 instead of the stock 600: set while the host has probed service 91
    /// (`MIIO_EXTENSIONS.md`), so a stock host keeps the stock range.
    pub pm25_wide: bool,
    /// Relative humidity 3:7, integer percent.
    pub humidity: Option<u8>,
    /// Temperature 3:8, in 0.1 °C.
    pub temp_deci: Option<i16>,
    /// Stock fault number 2:1, in 0..=5.
    pub fault: u8,
    /// Filter life 4:3, percent.
    pub filter_life: Option<u8>,
    /// Filter hours 4:5.
    pub filter_hours: Option<u16>,
    /// Child lock 7:1.
    pub child_lock: bool,
    /// Display brightness 6:1, in 0..=2.
    pub brightness: u8,
    /// Buzzer 5:1.
    pub buzzer: bool,
    /// Measured fan speed 10:8, rpm. Read only; not reported.
    pub motor_rpm: Option<u16>,
    /// Fan speed the controller aims for 10:9, rpm. Read only; not reported.
    pub motor_set_rpm: Option<u16>,
    /// Filter door 15:5, `true` when open. Read only; not reported.
    pub door_open: bool,
    /// The stock properties beyond the ESP32 map: EEPROM settings, statistics, tag strings.
    pub ext: Ext,
    /// Service 91, our extension.
    pub service91: Service91,
}

/// Stock v17 properties the ESP32 map does not read. `None` (or the default) where this unit
/// has no value: a GET answers [`crate::code::FAILED`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ext {
    /// Filter lifetime 9:1, hours (2000–6000).
    pub filter_max_h: Option<u32>,
    /// Filter use 9:2, whole hours, unclamped (4:5 is the same value capped).
    pub filter_use_h: Option<u32>,
    /// Motor speeds 10:1–10:7, rpm, in property order.
    pub speeds: Option<[u32; 7]>,
    /// Favorite index 10:10 from the favorite speed: its place in the stock speed list, 15 when
    /// it is not one of them. Overrides [`View::favorite`] when set.
    pub favorite_index: Option<u8>,
    /// Use time 12:1, seconds.
    pub use_time_s: Option<u32>,
    /// Purified volume 13:1.
    pub purify_volume: Option<u32>,
    /// Sum and count of the AQI samples: 13:2 is the mean, 13:3 the count.
    pub aqi_sum: Option<u32>,
    /// See [`Ext::aqi_sum`].
    pub aqi_samples: Option<u32>,
    /// AQI band limits 13:4; the second is 13:6.
    pub aqi_bands: Option<[u16; 5]>,
    /// AQI band of the current reading 13:8 (0–5); `None` while there is no reading, when
    /// 13:5 is "waiting" and 13:7 is 1.
    pub aqi_level: Option<u8>,
    /// Last 13:9 written (AQI heartbeat).
    pub aqi_heartbeat: i32,
    /// Filter tag UID 14:1, as read.
    pub tag_uid: Option<[u8; 7]>,
    /// Tag pages 4–7, 14:2–14:5.
    pub tag_pages: Option<[u8; 16]>,
    /// App extra 15:1.
    pub app_extra: Option<i32>,
    /// Country 15:2 and 15:11.
    pub country: Option<i32>,
    /// Slave channel 15:3.
    pub channel: i32,
    /// Cola strings 15:4, two 16-byte EEPROM fields.
    pub cola: Option<[u8; 32]>,
    /// Reboot cause 15:6.
    pub reboot_cause: u8,
    /// Hardware version 15:8.
    pub hw_version: Option<i32>,
    /// I²C error count 15:9.
    pub i2c_errors: Option<u32>,
    /// Temperature unit 15:12 (0 Celsius, 1 Fahrenheit).
    pub temp_unit: Option<i32>,
}

impl Ext {
    /// The fields `properties_changed` carries (12:1, 13:1, 13:6, 14:1, 15:9, 15:12).
    const fn report_part(&self) -> Self {
        Self {
            filter_max_h: None,
            filter_use_h: None,
            speeds: None,
            favorite_index: self.favorite_index,
            use_time_s: self.use_time_s,
            purify_volume: self.purify_volume,
            aqi_sum: None,
            aqi_samples: None,
            aqi_bands: match self.aqi_bands {
                Some([_, good, ..]) => Some([0, good, 0, 0, 0]),
                None => None,
            },
            aqi_level: None,
            aqi_heartbeat: 0,
            tag_uid: self.tag_uid,
            tag_pages: None,
            app_extra: None,
            country: None,
            channel: 0,
            cola: None,
            reboot_cause: 0,
            hw_version: None,
            i2c_errors: self.i2c_errors,
            temp_unit: self.temp_unit,
        }
    }
}

impl View {
    /// The properties a `properties_changed` carries. A change elsewhere sends no report.
    pub(crate) fn report_part(&self) -> Self {
        Self {
            motor_rpm: None,
            motor_set_rpm: None,
            door_open: false,
            ext: self.ext.report_part(),
            service91: Service91::default(),
            ..*self
        }
    }
}
