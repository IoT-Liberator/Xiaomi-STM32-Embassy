//! MIIO v17 SET validation, result codes and EEPROM-backed values.

use miio_device::{PropertyWrite, WrittenValue, code};
use purifier_core::{Controller, Request};

use super::HostLink;
use super::write_models::mapped_code;
use super::write_property::apply_code;
use crate::eeprom_values;

use miio_device::profile::ranges::{AQI_HEARTBEAT_MAX, aqi_good_range};

impl HostLink {
    pub(super) fn write_v17_property(
        &mut self,
        ctl: &mut Controller,
        index: usize,
        prop: PropertyWrite,
    ) -> i32 {
        let (siid, piid) = (prop.siid, prop.piid);
        match (siid, piid, prop.value) {
            (6, 6, _) if self.miio.profile().field((siid, piid)).is_none() => code::UNKNOWN,
            // 3:6 is in the stock set table with no handler.
            (3, 6, _) => code::NOT_WRITABLE,
            // 13:9: the ESP32 writes 60 every 60 s as a keep-alive. Stored for the GET; the
            // sensor is read on its own schedule.
            (13, 9, WrittenValue::Int(value)) => {
                if (0..=AQI_HEARTBEAT_MAX).contains(&value) {
                    self.aqi_heartbeat = value;
                    code::OK
                } else {
                    code::BAD_VALUE
                }
            }
            // 6:6 switches the display, as in v17: off keeps the brightness and turns
            // the display off; on gives back the kept brightness when the display is off.
            (6, 6, WrittenValue::Bool(on)) => {
                let now = ctl.settings().brightness;
                let target = if on {
                    if now == 0 {
                        self.saved_brightness
                            .take()
                            .unwrap_or(self.product.wire.controls.brightness_max)
                    } else {
                        now
                    }
                } else {
                    if now != 0 {
                        self.saved_brightness = Some(now);
                    }
                    0
                };
                apply_code(ctl, Request::SetBrightness(target), code::FAILED)
            }
            // 10:8 sets the motor speed directly in v17: the fan runs at it
            // until the next power or mode change.
            (10, 8, WrittenValue::Int(value)) => {
                if eeprom_values::SPEED_RPM.contains(&value) {
                    self.motor_set = Some((value.unsigned_abs(), ctl.mode_gen()));
                    code::OK
                } else {
                    code::BAD_VALUE
                }
            }
            // 15:4 as in v17: the string fills the two 16-byte cola fields.
            (15, 4, WrittenValue::Text) => {
                // Only the first text in a batch has bytes. A later text
                // is unavailable, whereas an explicit empty string clears both fields.
                if self.miio.pending_text_index() != index {
                    return code::BAD_VALUE;
                }
                // As v17: at most the two fields, a longer value is cut.
                let mut cola = [0u8; 32];
                for (dst, src) in cola.iter_mut().zip(self.miio.pending_text()) {
                    *dst = *src;
                }
                let Some(values) = self.eeprom_values.as_mut() else {
                    return code::FAILED;
                };
                values.cola = cola;
                self.eeprom_values_changed = true;
                code::OK
            }
            (9, 1 | 2, _) | (10, 2 | 3 | 5..=7, _) | (13, 6, _) | (15, 1 | 11 | 12, _) => {
                if self.miio.profile().field((siid, piid)).is_none() {
                    return code::UNKNOWN;
                }
                self.write_eeprom_value(ctl, siid, piid, prop.value)
            }
            (10, 10, WrittenValue::Int(value)) => {
                let Ok(level) = u8::try_from(value) else {
                    return code::BAD_VALUE;
                };
                let result = apply_code(ctl, Request::SetFavoriteLevel(level), code::BAD_VALUE);
                if result == code::OK
                    && let (Some(values), Some(&rpm)) = (
                        self.eeprom_values.as_mut(),
                        self.product.speeds.favorite_rpm.get(usize::from(level)),
                    )
                {
                    // As in v17: the favorite speed becomes the listed speed.
                    values.speeds[eeprom_values::SPEED_FAVORITE] = rpm;
                    self.eeprom_values_changed = true;
                }
                result
            }
            _ => {
                use miio_device::profile::Field;
                let profile = self.miio.profile();
                match profile.field((siid, piid)) {
                    Some(
                        Field::Power
                        | Field::Mode
                        | Field::Buzzer
                        | Field::Brightness
                        | Field::ChildLock
                        | Field::Preset,
                    ) if (siid, piid) != (15, 10) => mapped_code(ctl, profile, prop),
                    _ => code::UNKNOWN,
                }
            }
        }
    }

    /// The EEPROM-backed properties. Without a recognised image they fail (-4004).
    fn write_eeprom_value(
        &mut self,
        ctl: &mut Controller,
        siid: u16,
        piid: u16,
        value: WrittenValue,
    ) -> i32 {
        let WrittenValue::Int(value) = value else {
            return code::BAD_VALUE;
        };
        let tag_writable = self.model_state.tag_writable;
        let Some(values) = self.eeprom_values.as_mut() else {
            return code::FAILED;
        };
        match (siid, piid) {
            (9, 1) if eeprom_values::FILTER_MAX_H.contains(&value) => {
                values.filter_max_h = value.unsigned_abs();
            }
            // 9:2 sets the filter use in hours, as in v17: up to the lifetime, and
            // only with a tag to write it to.
            (9, 2) => {
                if value < 0 || value.unsigned_abs() > values.filter_lifetime_hours() {
                    return code::BAD_VALUE;
                }
                if !tag_writable {
                    return code::NOT_WRITABLE;
                }
                self.filter_use_set = Some(value.unsigned_abs().saturating_mul(3600));
                return code::OK;
            }
            (10, piid) if eeprom_values::SPEED_RPM.contains(&value) => {
                let Some(slot) = usize::from(piid)
                    .checked_sub(1)
                    .and_then(|i| values.speeds.get_mut(i))
                else {
                    return code::UNKNOWN;
                };
                *slot = value.unsigned_abs();
                if usize::from(piid) == eeprom_values::SPEED_FAVORITE + 1 {
                    // Both properties edit the same preference. A custom RPM
                    // supersedes any preset earlier in this very batch.
                    if let Some(level) = self.product.speeds.favorite_index(*slot) {
                        let _ = ctl.apply(Request::SetFavoriteLevel(level));
                    } else {
                        ctl.set_calibrated_favorite(values.favorite_demand(self.product));
                    }
                }
            }
            (13, 6) if aqi_good_range().contains(&value) => values.aqi_good = value.unsigned_abs(),
            (15, 1) => values.app_extra = value,
            (15, 11) => values.country = value,
            // As in v17: 0 or 1, taken only while the country is 1.
            (15, 12) if value == 0 || value == 1 => {
                if values.country != 1 {
                    return code::OK;
                }
                values.temp_unit = value;
            }
            _ => return code::BAD_VALUE,
        }
        self.eeprom_values_changed = true;
        code::OK
    }
}
