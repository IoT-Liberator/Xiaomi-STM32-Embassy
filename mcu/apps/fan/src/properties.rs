//! Fan-specific property IDs and named settings, independent of UART framing.

use smartmi_link::{Dialect, Properties, Protocol, Value, WriteStatus, code};

use crate::{Fan, Mode, Speed, products::Percentage};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Setting {
    Power,
    Mode,
    Gear,
    Speed,
    NaturalLevel,
    Swing,
    Angle,
    ChildLock,
    Buzzer,
    Brightness,
    OffDelay,
    Humidity,
    Temperature,
}

impl Setting {
    fn requires_power(self, percentage: Percentage) -> bool {
        // A gear can start any fan. Starting from a percentage depends
        // on the selected wind controls.
        match self {
            Self::Mode | Self::Angle | Self::Swing | Self::OffDelay => true,
            Self::Speed => percentage == Percentage::StraightWhenRunning,
            Self::NaturalLevel => true,
            _ => false,
        }
    }

    pub(super) fn legacy(name: &str) -> Option<Self> {
        Some(match name {
            "power" => Self::Power,
            "mode" => Self::Mode,
            "fan_level" => Self::Gear,
            "speed_level" => Self::Speed,
            "natural_level" => Self::NaturalLevel,
            "angle_enable" => Self::Swing,
            "angle" => Self::Angle,
            "child_lock" => Self::ChildLock,
            "buzzer" => Self::Buzzer,
            "led_b" => Self::Brightness,
            "poweroff_time" => Self::OffDelay,
            _ => return None,
        })
    }

    pub(super) fn numeric(siid: u16, piid: u16) -> Option<Self> {
        Some(match (siid, piid) {
            (2, 1) => Self::Power,
            (2, 2) => Self::Gear,
            (2, 3) => Self::Swing,
            (2, 5) => Self::Angle,
            (2, 7) => Self::Mode,
            (2, 10) => Self::OffDelay,
            (3, 1) => Self::ChildLock,
            (4, 3) => Self::Brightness,
            (5, 1) => Self::Buzzer,
            (6, 8) => Self::Speed,
            (7, 1) => Self::Humidity,
            (7, 7) => Self::Temperature,
            _ => return None,
        })
    }
}

impl Properties for Fan {
    fn protocol(&self) -> &'static Protocol {
        &self.product.protocol
    }

    fn read_error(&self, status: i32) -> i32 {
        if status == code::NOT_FOUND {
            -4005
        } else {
            status
        }
    }

    fn write_error(&self, _: u16, _: u16, status: i32) -> WriteStatus {
        match status {
            // Omit the address only for a single missing setter.
            code::NOT_WRITABLE | code::UNKNOWN => WriteStatus::NoHandler(status),
            code::BAD_VALUE => WriteStatus::Rejected(-4003),
            _ => WriteStatus::Rejected(status),
        }
    }

    fn numeric_mask(&self, siid: u16, piid: u16) -> u8 {
        self.numeric_settings_mask(siid, piid)
    }

    fn legacy_mask(&self, name: &str) -> u8 {
        self.legacy_settings_mask(name)
    }

    fn take_event(&mut self) -> Option<smartmi_link::Event> {
        core::mem::take(&mut self.stall_pending).then_some(smartmi_link::Event::FanStalled)
    }

    fn report_fields(&self) -> smartmi_link::Fields {
        match self.product.protocol.dialect {
            Dialect::Legacy => smartmi_link::Fields::Legacy(&[
                "speed_level",
                "natural_level",
                "fan_level",
                "power",
                "angle_enable",
                "angle",
                "child_lock",
                "buzzer",
                "led_b",
                "poweroff_time",
            ]),
            Dialect::Numeric => smartmi_link::Fields::Numeric(&[
                (2, 2),
                (6, 8),
                (2, 7),
                (2, 1),
                (2, 3),
                (2, 5),
                (2, 10),
                (3, 1),
                (4, 3),
                (5, 1),
                (7, 7),
                (7, 1),
            ]),
        }
    }

    fn read_legacy(&self, name: &str) -> Result<Value, i32> {
        if self.product.protocol.dialect != Dialect::Legacy {
            return Err(code::NOT_FOUND);
        }
        let setting = Setting::legacy(name).ok_or(code::NOT_FOUND)?;
        self.read(setting, Dialect::Legacy)
    }

    fn write_legacy(&mut self, name: &str, value: Value) -> Result<(), i32> {
        if self.product.protocol.dialect != Dialect::Legacy {
            return Err(code::UNKNOWN);
        }
        let setting = Setting::legacy(name).ok_or(code::UNKNOWN)?;
        self.write(setting, Dialect::Legacy, value)
    }

    fn read_numeric(&self, siid: u16, piid: u16) -> Result<Value, i32> {
        if self.product.protocol.dialect != Dialect::Numeric {
            return Err(code::NOT_FOUND);
        }
        let setting = Setting::numeric(siid, piid).ok_or(code::NOT_FOUND)?;
        self.read(setting, Dialect::Numeric)
    }

    fn write_numeric(&mut self, siid: u16, piid: u16, value: Value) -> Result<(), i32> {
        if self.product.protocol.dialect != Dialect::Numeric {
            return Err(code::UNKNOWN);
        }
        let setting = Setting::numeric(siid, piid).ok_or(code::UNKNOWN)?;
        self.write(setting, Dialect::Numeric, value)
    }
}

impl Fan {
    fn read(&self, setting: Setting, dialect: Dialect) -> Result<Value, i32> {
        Ok(match setting {
            Setting::Power => flag_value(self.on, dialect),
            Setting::Mode => match (self.wind.mode, dialect) {
                (Mode::Natural, Dialect::Legacy) => Value::Text("natural"),
                (Mode::Straight, Dialect::Legacy) => Value::Text("normal"),
                (Mode::Natural, Dialect::Numeric) => Value::Int(0),
                (Mode::Straight, Dialect::Numeric) => Value::Int(1),
            },
            Setting::Gear => Value::Int(self.wind.gear(self.product.gears).into()),
            Setting::NaturalLevel if self.wind.mode == Mode::Straight => Value::Int(0),
            Setting::Speed | Setting::NaturalLevel => Value::Int(
                self.wind
                    .percent(self.product.gears)
                    .ok_or(code::FAILED)?
                    .into(),
            ),
            Setting::Swing => flag_value(self.oscillating, dialect),
            Setting::Angle => Value::Int(self.angle.into()),
            Setting::ChildLock => flag_value(self.child_lock, dialect),
            Setting::Buzzer if dialect == Dialect::Legacy => Value::Int(i32::from(self.buzzer)),
            Setting::Buzzer => Value::Bool(self.buzzer != 0),
            Setting::Brightness => Value::Int(self.brightness.into()),
            Setting::OffDelay => Value::Int(
                i32::try_from(self.remaining_ms.div_ceil(1000)).map_err(|_| code::FAILED)?,
            ),
            Setting::Humidity => {
                Value::Int(self.climate.ok_or(code::FAILED)?.humidity_percent.into())
            }
            Setting::Temperature => {
                Value::DecimalTenths(self.climate.ok_or(code::FAILED)?.temperature_tenths_c)
            }
        })
    }

    fn write(&mut self, setting: Setting, dialect: Dialect, value: Value) -> Result<(), i32> {
        let legacy = dialect == Dialect::Legacy;
        let controls = self.product.controls;
        if !self.on && setting.requires_power(controls.percentage) {
            return Err(if legacy {
                code::POWER_OFF
            } else {
                code::FAILED
            });
        }
        match setting {
            Setting::Power => self.set_power(flag(value, dialect)?),
            Setting::Mode => self.wind.mode = mode(value, dialect)?,
            Setting::Gear => {
                self.select_speed(Speed::Gear(level(value, 1, self.product.gear_count())?))
            }
            Setting::Speed => {
                let percent = level(value, 1, 100)?;
                self.select_speed(Speed::Percent(percent));
                if controls.percentage == Percentage::StraightWhenRunning {
                    self.wind.mode = Mode::Straight;
                }
            }
            Setting::NaturalLevel => self.wind.set_natural_percent(level(value, 0, 100)?),
            Setting::Swing => self.oscillating = flag(value, dialect)?,
            Setting::Angle => {
                self.angle = level(value, controls.min_angle, controls.max_angle)?;
                self.oscillating = true;
            }
            Setting::ChildLock => self.child_lock = flag(value, dialect)?,
            Setting::Buzzer if legacy => self.buzzer = level(value, 0, controls.buzzer.max())?,
            Setting::Buzzer => {
                self.buzzer = if flag(value, dialect)? {
                    controls.buzzer.max()
                } else {
                    0
                }
            }
            Setting::Brightness => self.brightness = level(value, 0, controls.brightness_max)?,
            Setting::OffDelay => {
                let maximum = controls.max_delay_seconds;
                let Value::Int(seconds @ 0..) = value else {
                    return Err(code::BAD_VALUE);
                };
                if seconds > maximum {
                    return Err(code::BAD_VALUE);
                }
                self.remaining_ms = u64::try_from(seconds).map_err(|_| code::BAD_VALUE)? * 1000;
            }
            Setting::Humidity | Setting::Temperature => return Err(code::NOT_WRITABLE),
        }
        Ok(())
    }
}

fn flag(value: Value, dialect: Dialect) -> Result<bool, i32> {
    match (value, dialect) {
        (Value::Bool(on), Dialect::Numeric) => Ok(on),
        (Value::Text("on"), Dialect::Legacy) => Ok(true),
        (Value::Text("off"), Dialect::Legacy) => Ok(false),
        _ => Err(code::BAD_VALUE),
    }
}

fn flag_value(on: bool, dialect: Dialect) -> Value {
    match (on, dialect) {
        (_, Dialect::Numeric) => Value::Bool(on),
        (true, Dialect::Legacy) => Value::Text("on"),
        (false, Dialect::Legacy) => Value::Text("off"),
    }
}

fn mode(value: Value, dialect: Dialect) -> Result<Mode, i32> {
    match (value, dialect) {
        (Value::Text("natural"), Dialect::Legacy) | (Value::Int(0), Dialect::Numeric) => {
            Ok(Mode::Natural)
        }
        (Value::Text("normal"), Dialect::Legacy) | (Value::Int(1), Dialect::Numeric) => {
            Ok(Mode::Straight)
        }
        _ => Err(code::BAD_VALUE),
    }
}

fn level(value: Value, min: u8, max: u8) -> Result<u8, i32> {
    let Value::Int(level) = value else {
        return Err(code::BAD_VALUE);
    };
    u8::try_from(level)
        .ok()
        .filter(|level| (min..=max).contains(level))
        .ok_or(code::BAD_VALUE)
}
