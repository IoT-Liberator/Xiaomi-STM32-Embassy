//! What the host can read: the settings and the latest snapshot as the values of the properties. The
//! link makes them anew for each line it sends.
//!
//! The installed version (91:5) stays fixed. Both schedules initialise
//! `identity.fw` in `mcu/apps/purifier/src/runtime.rs`. See `version.rs` in
//! link-service for selection and `wire_value.rs` in miio-device for encoding.

use miio_device::{Ext, LastStop, Service91, View, caps};
use purifier_core::Settings;

use super::Front;
use crate::stock;
use crate::{Snapshot, fault_mask, mode_code};

impl Front {
    pub(super) fn view_of(&self, settings: Settings, snap: Snapshot) -> View {
        let particles = snap.particles;
        let mut ext_caps = caps::PAIRING_CODE | caps::WINDOW_INDICATOR | caps::IDENTIFY;
        if self.curve_ready {
            ext_caps |= caps::CURVES;
        }
        if particles.pm1.is_some() || particles.pm10.is_some() {
            ext_caps |= caps::PM1_PM10;
        }
        if particles.fan.is_some() {
            ext_caps |= caps::SENSOR_FAN;
        }
        if particles.serial.is_some() {
            ext_caps |= caps::SENSOR_SERIAL;
        }
        let fw = self.identity.fw;
        let faults = fault_mask(&snap);
        let service91 = Service91 {
            caps: ext_caps,
            faults,
            image: self.identity.image,
            version: (fw.major, fw.minor, fw.patch, fw.build),
            uid: self.identity.uid,
            last_stop: self.identity.last_stop.unwrap_or(LastStop {
                cause: self.reboot_cause,
                note: None,
            }),
            pm1: particles.pm1,
            pm10: particles.pm10,
            sensor_fan: particles.fan,
            sensor_serial: particles.serial,
            sensor_kind: particles.kind,
            curve: snap.curve.map(|c| c.fields),
        };
        let bands = self.stock.map_or(stock::STOCK_BANDS, |s| s.bands());
        let ext = Ext {
            filter_max_h: self.stock.map(|s| s.filter_max_h),
            filter_use_h: snap.filter.map(|life| u32::from(life.used_hours)),
            speeds: self.stock.map(|s| s.speeds),
            favorite_index: self.stock.map(|s| s.favorite_index()),
            use_time_s: self.stock.map(|s| s.use_time_s),
            purify_volume: self.stock.map(|s| s.purify_volume),
            aqi_sum: self.stock.map(|s| s.aqi_sum),
            aqi_samples: self.stock.map(|s| s.aqi_samples),
            aqi_bands: Some(bands),
            aqi_level: snap.pm25.map(|pm| stock::aqi_band(pm, bands)),
            aqi_heartbeat: self.aqi_heartbeat,
            tag_uid: snap.filter_tag.map(|tag| tag.uid),
            tag_pages: snap.filter_tag.and_then(|tag| tag.pages),
            app_extra: self.stock.map(|s| s.app_extra),
            country: self.stock.map(|s| s.country),
            channel: 0,
            cola: self.stock.map(|s| s.cola),
            reboot_cause: self.reboot_cause,
            hw_version: self.stock.map(|s| s.hw_version),
            i2c_errors: self.stock.map(|s| s.i2c_errors),
            temp_unit: self.stock.map(|s| s.temp_unit),
        };
        View {
            product: self.product,
            power: settings.power,
            mode: mode_code(settings.mode),
            preset: settings.fan_level,
            favorite: settings.favorite_level,
            pm25: snap.pm25,
            pm25_wide: self.miio.armed(),
            humidity: humidity_percent(snap.rh),
            temp_deci: snap.temp,
            fault: if self.miio.profile().stalled.is_some() {
                if snap.pm_fault {
                    1
                } else if snap.th_fault {
                    2
                } else {
                    self.missing_filter()
                }
            } else {
                stock_fault(&snap)
            },
            filter_life: snap.filter.map(|life| life.life_pct),
            filter_hours: snap
                .filter
                .map(|life| life.used_hours.min(self.miio.profile().hours_limit)),
            child_lock: settings.child_lock,
            brightness: self.miio.profile().brightness(settings.brightness),
            buzzer: settings.buzzer,
            motor_rpm: snap.motor.map(|motor| motor.rpm),
            motor_set_rpm: snap.motor.map(|motor| motor.target_rpm),
            door_open: snap.door_open,
            ext,
            service91,
        }
    }

    /// Fault number of a missing filter, the last in rank.
    const fn missing_filter(&self) -> u8 {
        if self.product.filter_missing {
            return 4;
        }
        0
    }
}

/// One stock fault number: 1 m1_run, 2 m1_stuck, 3 no_sensor, 4 a temperature/humidity fault.
/// A latched motor fault wins, then a stall backoff, then the PM sensor, then the TH sensor.
/// Door and the NVM flag are not stock fault numbers.
fn stock_fault(snap: &Snapshot) -> u8 {
    if snap.latched {
        2
    } else if snap.stall_backoff {
        1
    } else if snap.pm_fault {
        3
    } else if snap.th_fault {
        4
    } else {
        0
    }
}

/// MIIO 3:7 is an integer percent. The snapshot is 0.1 %RH.
fn humidity_percent(rh_permille: Option<u16>) -> Option<u8> {
    let permille = rh_permille?;
    let rounded = permille.saturating_add(5).checked_div(10)?;
    u8::try_from(rounded.min(100)).ok()
}
