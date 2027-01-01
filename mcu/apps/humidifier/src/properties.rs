//! Numeric property addresses for CA4, checked against the public MIoT
//! specification and the community UART configuration.

use smartmi_link::{
    Properties, Protocol, Value, WriteStatus,
    code::{BAD_VALUE, FAILED, NOT_FOUND, NOT_WRITABLE, UNKNOWN},
};

use crate::{FanLevel, Humidifier};

pub(super) enum Property {
    On,
    Fault,
    FanLevel,
    TargetHumidity,
    WaterLevel,
    Dry,
    PoweredSeconds,
    Auxiliary(usize),
    Temperature,
    Fahrenheit,
    RelativeHumidity,
    Alarm,
    Brightness,
    ControlsLocked,
    ActualSpeed,
    Clean,
}

impl Property {
    pub(super) fn at(siid: u16, piid: u16) -> Option<Self> {
        match (siid, piid) {
            (2, 1) => Some(Self::On),
            (2, 2) => Some(Self::Fault),
            (2, 5) => Some(Self::FanLevel),
            (2, 6) => Some(Self::TargetHumidity),
            (2, 7) => Some(Self::WaterLevel),
            (2, 8) => Some(Self::Dry),
            (2, 9) => Some(Self::PoweredSeconds),
            (2, 10..=11) => Some(Self::Auxiliary(usize::from(piid - 10))),
            (3, 7) => Some(Self::Temperature),
            (3, 8) => Some(Self::Fahrenheit),
            (3, 9) => Some(Self::RelativeHumidity),
            (4, 1) => Some(Self::Alarm),
            (5, 2) => Some(Self::Brightness),
            (6, 1) => Some(Self::ControlsLocked),
            (7, 1) => Some(Self::ActualSpeed),
            (7, 5) => Some(Self::Clean),
            _ => None,
        }
    }
}

impl Properties for Humidifier {
    fn protocol(&self) -> &'static Protocol {
        &self.product.protocol
    }

    fn write_error(&self, siid: u16, piid: u16, status: i32) -> WriteStatus {
        if status == BAD_VALUE && matches!((siid, piid), (2, 1 | 5 | 6) | (5, 2)) {
            WriteStatus::Rejected(-4002)
        } else {
            WriteStatus::Rejected(status)
        }
    }

    fn numeric_mask(&self, siid: u16, piid: u16) -> u8 {
        self.numeric_settings_mask(siid, piid)
    }

    fn report_fields(&self) -> smartmi_link::Fields {
        smartmi_link::Fields::Numeric(&[
            (2, 1),
            (2, 2),
            (2, 5),
            (2, 6),
            (2, 7),
            (2, 8),
            (3, 7),
            (3, 8),
            (3, 9),
            (4, 1),
            (5, 2),
            (6, 1),
            (7, 1),
            (7, 5),
        ])
    }

    fn read_numeric(&self, siid: u16, piid: u16) -> Result<Value, i32> {
        let observations = self.observations;
        match Property::at(siid, piid).ok_or(NOT_FOUND)? {
            Property::On => Ok(Value::Bool(self.on)),
            Property::FanLevel => Ok(Value::Int(self.fan_level as i32)),
            Property::TargetHumidity => Ok(Value::Int(i32::from(self.target_humidity))),
            Property::Dry => Ok(Value::Bool(self.dry_enabled)),
            Property::PoweredSeconds => Ok(Value::Int(self.power_time.seconds())),
            Property::Auxiliary(index) => self
                .auxiliary_fields()
                .get(index)
                .copied()
                .flatten()
                .map(|v| Value::Int(i32::from(v)))
                .ok_or(FAILED),
            Property::Alarm => Ok(Value::Bool(self.alarm_enabled)),
            Property::Brightness => Ok(Value::Int(i32::from(self.brightness))),
            Property::ControlsLocked => Ok(Value::Bool(self.controls_locked)),
            Property::Clean => Ok(Value::Bool(self.clean_requested)),
            Property::Fault => measurement(observations.fault_code, 15),
            Property::WaterLevel => measurement(
                observations.water_level,
                self.product.limits.max_water_raw.into(),
            ),
            Property::Temperature => observations
                .temperature_tenths_celsius
                .map(Value::DecimalTenths)
                .ok_or(FAILED),
            Property::Fahrenheit => self
                .temperature_tenths_fahrenheit
                .map(Value::DecimalTenths)
                .ok_or(FAILED),
            Property::RelativeHumidity => measurement(observations.relative_humidity_percent, 100),
            Property::ActualSpeed => measurement(
                observations.actual_speed_rpm,
                self.product.limits.max_speed_rpm.into(),
            ),
        }
    }

    fn write_numeric(&mut self, siid: u16, piid: u16, value: Value) -> Result<(), i32> {
        // CA4 0017 rejects writes to 2:3 even though a read has no
        // value. Its function is unknown. Never change a setting here.
        if self
            .observed
            .is_some_and(|profile| profile.reserved_writes.contains(&(siid, piid)))
        {
            return Err(NOT_WRITABLE);
        }
        match Property::at(siid, piid).ok_or(UNKNOWN)? {
            Property::On => self.set_power(boolean(value)?),
            Property::FanLevel if self.observations.water_level == Some(0) => {
                return Err(NOT_WRITABLE);
            }
            Property::FanLevel => {
                let Value::Int(level) = value else {
                    return Err(BAD_VALUE);
                };
                self.fan_level = FanLevel::from_wire(level).ok_or(BAD_VALUE)?;
            }
            Property::TargetHumidity => {
                self.target_humidity = integer_in(
                    value,
                    self.product.limits.min_humidity,
                    self.product.limits.max_humidity,
                )?
            }
            Property::Dry => self.dry_enabled = boolean(value)?,
            Property::Alarm => self.alarm_enabled = boolean(value)?,
            Property::Brightness => {
                self.brightness = integer_in(value, 0, self.product.limits.max_brightness)?
            }
            Property::ControlsLocked => self.controls_locked = boolean(value)?,
            Property::Clean => self.clean_requested = boolean(value)?,
            Property::Fault
            | Property::PoweredSeconds
            | Property::Auxiliary(_)
            | Property::WaterLevel
            | Property::Temperature
            | Property::Fahrenheit
            | Property::RelativeHumidity
            | Property::ActualSpeed => return Err(NOT_WRITABLE),
        }
        Ok(())
    }
}

fn measurement<T: Into<i32>>(value: Option<T>, maximum: i32) -> Result<Value, i32> {
    value
        .map(Into::into)
        .filter(|value| (0..=maximum).contains(value))
        .map(Value::Int)
        .ok_or(FAILED)
}

fn boolean(value: Value) -> Result<bool, i32> {
    match value {
        Value::Bool(value) => Ok(value),
        _ => Err(BAD_VALUE),
    }
}

fn integer_in(value: Value, minimum: u8, maximum: u8) -> Result<u8, i32> {
    match value {
        Value::Int(value) if (i32::from(minimum)..=i32::from(maximum)).contains(&value) => {
            Ok(value as u8)
        }
        _ => Err(BAD_VALUE),
    }
}
