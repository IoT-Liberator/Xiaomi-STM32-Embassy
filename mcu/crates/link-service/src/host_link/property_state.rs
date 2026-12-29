//! Property values for GET replies and spontaneous reports.
//! HostLink::poll_tx builds one view from settings and the latest snapshot
//! at transmit time. Both paths use the same units and missing-value rules.
//!
//! The installed version (91:5) stays fixed. The application supplies
//! `identity.fw` at startup. See `version.rs` in
//! link-service for selection and `wire_value.rs` in miio-device for encoding.

use miio_device::profile::{Dialect, FaultEncoding};
use miio_device::{DeviceState, LastStop, Service91, Values3h, capabilities};
use purifier_core::Settings;
use purifier_profiles::Hardware;

use super::HostLink;
use crate::eeprom_values;
use crate::{Snapshot, fault_mask, mode_code};

impl HostLink {
    pub(super) fn build_property_state(
        &self,
        settings: Settings,
        snap: Snapshot,
        now_ms: u64,
    ) -> DeviceState {
        let particles = snap.particles;
        let mut ext_caps =
            capabilities::PAIRING_CODE | capabilities::WINDOW_INDICATOR | capabilities::IDENTIFY;
        if self.air.is_some() {
            ext_caps |= capabilities::EXTERNAL_AIR;
        }
        if self.particles.is_some() {
            ext_caps |= capabilities::PARTICLE_DIAGNOSTICS;
        }
        if self.curve_ready {
            ext_caps |= capabilities::CURVES;
        }
        if particles.pm1.is_some() || particles.pm10.is_some() {
            ext_caps |= capabilities::PM1_PM10;
        }
        if particles.fan.is_some() {
            ext_caps |= capabilities::SENSOR_FAN;
        }
        if particles.serial.is_some() {
            ext_caps |= capabilities::SENSOR_SERIAL;
        }
        let fw = self.identity.fw;
        let faults = fault_mask(&snap);
        let service91 = Service91 {
            capabilities: ext_caps,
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
            coarse: self.model_state.coarse,
            tvoc_ppb: self.air.as_ref().and_then(|air| air.native_ppb(now_ms)),
            estimated_tvoc_ppb: self.air.as_ref().and_then(|air| air.estimated_ppb(now_ms)),
            curve: snap.curve.map(|c| c.fields),
        };
        let profile = self.miio.profile();
        let values_3h = match profile.dialect {
            Dialect::V17 => self.v17_values(snap),
            Dialect::Mapped => Values3h::default(),
        };
        DeviceState {
            model_state: miio_device::profile::ModelState {
                radio_country: self.miio.country_code(),
                ..self.model_state
            },
            power: settings.power,
            mode: mode_code(settings.mode),
            preset: settings.fan_level,
            // Both index-based profiles report 14 with an erased Favorite byte.
            favorite: if self.model_state.favorite_unset {
                14
            } else {
                settings.favorite_level
            },
            pm25: self.wire_pm25(snap),
            pm25_wide: self.miio.extended(),
            humidity: humidity_percent(snap.rh),
            temp_deci: snap.temp,
            fault: match profile.fault_encoding {
                FaultEncoding::Priority => priority_fault(&snap),
                FaultEncoding::Sensor if snap.pm_fault => 1,
                FaultEncoding::Sensor if snap.th_fault => 2,
                FaultEncoding::Sensor if self.model_state.filter_missing => 4,
                FaultEncoding::Sensor => 0,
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
            values_3h,
            service91,
        }
    }

    /// Apply the factory PM2.5 encodings only when building the radio view.
    fn wire_pm25(&self, snap: Snapshot) -> Option<u16> {
        let pm25 = snap.pm25?;
        if snap.particles.kind == Some(0x42)
            && self.hardware != Hardware::Mb3
            && let Some(raw) = snap.raw_pm25
        {
            return Some(drv_pms::stock_h42(raw));
        }
        let pm25 = match (self.hardware, snap.particles.kind) {
            (Hardware::Meb1, Some(0x44)) => pm25.clamp(1, 600),
            (Hardware::Za1, Some(0x44)) => pm25.max(1),
            _ => pm25,
        };
        Some(pm25)
    }

    /// Legacy v17 fields backed by the unit's EEPROM and live readings.
    fn v17_values(&self, snap: Snapshot) -> Values3h {
        let bands = self
            .eeprom_values
            .map_or(purifier_profiles::whole_hz::STOCK_PM25_BANDS, |s| s.bands());
        let radio_settings = self
            .eeprom_values
            .map(eeprom_values::EepromValues::for_radio);
        Values3h {
            filter_max_h: radio_settings.map(|s| s.filter_max_h),
            filter_use_h: snap.filter.map(|life| u32::from(life.used_hours)),
            speeds: radio_settings.map(|s| s.speeds),
            favorite_index: radio_settings.map(|s| s.favorite_index()),
            use_time_s: self.eeprom_values.map(|s| s.use_time_s),
            purify_volume: self.eeprom_values.map(|s| s.purify_volume),
            aqi_sum: self.eeprom_values.map(|s| s.aqi_sum),
            aqi_samples: self.eeprom_values.map(|s| s.aqi_samples),
            aqi_bands: Some(bands),
            aqi_level: snap.pm25.map(|pm| eeprom_values::aqi_band(pm, bands)),
            aqi_heartbeat: self.aqi_heartbeat,
            tag_uid: snap.filter_tag.map(|tag| tag.uid),
            tag_pages: snap.filter_tag.and_then(|tag| tag.pages),
            app_extra: self.eeprom_values.map(|s| s.app_extra),
            country: self.eeprom_values.map(|s| s.country),
            channel: 0,
            cola: self.eeprom_values.map(|s| s.cola),
            reboot_cause: self.reboot_cause,
            hw_version: self.eeprom_values.map(|s| s.hw_version),
            i2c_errors: self.eeprom_values.map(|s| s.i2c_errors),
            temp_unit: radio_settings.map(|s| s.temp_unit),
        }
    }
}

/// One stock fault number: 1 m1_run, 2 m1_stuck, 3 no_sensor, 4 a temperature/humidity fault.
/// A latched motor fault wins, then a stall backoff, then the PM sensor, then the TH sensor.
/// Door and the NVM flag are not stock fault numbers.
fn priority_fault(snap: &Snapshot) -> u8 {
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
