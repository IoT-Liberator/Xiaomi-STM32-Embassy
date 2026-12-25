//! Writes of the 3H, with the checks and result codes of its original firmware, and the values it
//! keeps in the EEPROM.

use miio_device::{Scalar, SetProp, code};
use purifier_core::{Controller, Request};

use super::Front;
use super::write_property::apply_code;
use crate::mode_from_code;
use crate::stock::{self, Stock};

/// Largest value of MIIO 13:9 (AQI update heartbeat) the schema allows.
const AQI_HEARTBEAT_MAX: i32 = 65_534;

impl Front {
    pub(super) fn mb3_code(&mut self, ctl: &mut Controller, index: usize, prop: SetProp) -> i32 {
        let (siid, piid) = (prop.siid, prop.piid);
        match (siid, piid, prop.value) {
            // 3:6 is in the stock set table with no handler.
            (3, 6, _) => code::NOT_WRITABLE,
            // 13:9: the ESP32 writes 60 every 60 s as a keep-alive. Stored for the GET; the
            // sensor is read on its own schedule.
            (13, 9, Scalar::Int(value)) => {
                if (0..=AQI_HEARTBEAT_MAX).contains(&value) {
                    self.aqi_heartbeat = value;
                    code::OK
                } else {
                    code::BAD_VALUE
                }
            }
            // 6:6 switches the display (v17 `0x08011EB0`): off keeps the brightness and turns
            // the display off; on gives back the kept brightness when the display is off.
            (6, 6, Scalar::Bool(on)) => {
                let now = ctl.settings().brightness;
                let target = if on {
                    if now == 0 {
                        self.saved_brightness
                            .take()
                            .unwrap_or(purifier_core::BRIGHTNESS_MAX)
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
            // 10:8 sets the motor speed directly in v17 (`0x08012044`): the fan runs at it
            // until the next power or mode change.
            (10, 8, Scalar::Int(value)) => {
                if stock::SPEED_RPM.contains(&value) {
                    self.motor_set = Some(value.unsigned_abs());
                    code::OK
                } else {
                    code::BAD_VALUE
                }
            }
            // 15:4 (v17 `0x0801253C`): the string fills the two 16-byte cola fields.
            (15, 4, Scalar::Text) => {
                // As v17: at most the two fields, a longer value is cut.
                let mut cola = [0u8; 32];
                if self.miio.set_text_index() == index {
                    for (dst, src) in cola.iter_mut().zip(self.miio.set_text()) {
                        *dst = *src;
                    }
                }
                let Some(stock) = self.stock.as_mut() else {
                    return code::FAILED;
                };
                stock.cola = cola;
                self.stock_changed = true;
                code::OK
            }
            (9, 1 | 2, _) | (10, 2 | 3 | 5..=7, _) | (13, 6, _) | (15, 1 | 11 | 12, _) => {
                self.stock_code(ctl, siid, piid, prop.value)
            }
            (10, 10, Scalar::Int(value)) => {
                let Ok(level) = u8::try_from(value) else {
                    return code::BAD_VALUE;
                };
                let result = apply_code(ctl, Request::SetFavoriteLevel(level), code::BAD_VALUE);
                if result == code::OK
                    && let (Some(stock), Some(&rpm)) = (
                        self.stock.as_mut(),
                        stock::FAVORITE_RPM.get(usize::from(level)),
                    )
                {
                    // v17 `0x08018890`: the favorite speed becomes the listed speed.
                    stock.speeds[stock::SPEED_FAVORITE] = rpm;
                    self.stock_changed = true;
                }
                result
            }
            _ if !writable(siid, piid) => code::UNKNOWN,
            _ => match request_of(prop) {
                Some(request) => apply_code(ctl, request, code::BAD_VALUE),
                None => code::BAD_VALUE,
            },
        }
    }

    /// The EEPROM-backed properties. Without a recognised image they fail (-4004).
    fn stock_code(&mut self, ctl: &mut Controller, siid: u16, piid: u16, value: Scalar) -> i32 {
        let Scalar::Int(value) = value else {
            return code::BAD_VALUE;
        };
        let tag_present = self.tag_present;
        let Some(stock) = self.stock.as_mut() else {
            return code::FAILED;
        };
        match (siid, piid) {
            (9, 1) if stock::FILTER_MAX_H.contains(&value) => {
                stock.filter_max_h = value.unsigned_abs();
            }
            // 9:2 sets the filter use in hours (v17 `0x0801223C`): up to the lifetime, and
            // only with a tag to write it to.
            (9, 2) => {
                if value < 0 || value.unsigned_abs() > stock.filter_max_h {
                    return code::BAD_VALUE;
                }
                if !tag_present {
                    return code::NOT_WRITABLE;
                }
                self.filter_use_set = Some(value.unsigned_abs().saturating_mul(3600));
                return code::OK;
            }
            (10, piid) if stock::SPEED_RPM.contains(&value) => {
                let Some(slot) = usize::from(piid)
                    .checked_sub(1)
                    .and_then(|i| stock.speeds.get_mut(i))
                else {
                    return code::UNKNOWN;
                };
                *slot = value.unsigned_abs();
                if usize::from(piid) == stock::SPEED_FAVORITE + 1
                    && let Some(level) = stock::favorite_index(value.unsigned_abs())
                {
                    // A listed speed is also that favorite level.
                    let _ = ctl.apply(Request::SetFavoriteLevel(level));
                }
            }
            (13, 6) if Stock::aqi_good_ok(value) => stock.aqi_good = value.unsigned_abs(),
            (15, 1) => stock.app_extra = value,
            (15, 11) => stock.country = value,
            // v17 `0x08019198`: 0 or 1, taken only while the country is 1.
            (15, 12) if value == 0 || value == 1 => {
                if stock.country != 1 {
                    return code::OK;
                }
                stock.temp_unit = value;
            }
            _ => return code::BAD_VALUE,
        }
        self.stock_changed = true;
        code::OK
    }
}

/// Properties this device writes through [`request_of`].
fn writable(siid: u16, piid: u16) -> bool {
    matches!((siid, piid), (2, 2 | 4 | 5) | (5, 1) | (6, 1) | (7, 1))
}

fn request_of(prop: SetProp) -> Option<Request> {
    match (prop.siid, prop.piid, prop.value) {
        (2, 2, Scalar::Bool(value)) => Some(Request::SetPower(value)),
        (2, 5, Scalar::Int(value)) => mode_from_code(value).map(Request::SetMode),
        (2, 4, Scalar::Int(value)) => u8::try_from(value).ok().map(Request::SetFanLevel),
        (5, 1, Scalar::Bool(value)) => Some(Request::SetBuzzer(value)),
        (6, 1, Scalar::Int(value)) => u8::try_from(value)
            .ok()
            .filter(|level| *level <= purifier_core::BRIGHTNESS_MAX)
            .map(|level| Request::SetBrightness(miio_brightness(level))),
        (7, 1, Scalar::Bool(value)) => Some(Request::SetChildLock(value)),
        _ => None,
    }
}

/// MIIO 6:1 counts down (0 brightest, 2 off); the settings count up (2 bright, 0 off).
const fn miio_brightness(level: u8) -> u8 {
    purifier_core::BRIGHTNESS_MAX.saturating_sub(level)
}
