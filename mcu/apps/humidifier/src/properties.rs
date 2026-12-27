//! Numeric property addresses for CA4, checked against the public MIoT
//! specification and the community UART configuration.

use smartmi_link::{
    Properties, Revision, Value,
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
    fn model(&self) -> smartmi_link::Model {
        smartmi_link::Model::Ca4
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
            Property::WaterLevel => measurement(observations.water_level, 128),
            Property::Temperature => observations
                .temperature_tenths_celsius
                .map(Value::DecimalTenths)
                .ok_or(FAILED),
            Property::Fahrenheit => self
                .temperature_tenths_fahrenheit
                .map(Value::DecimalTenths)
                .ok_or(FAILED),
            Property::RelativeHumidity => measurement(observations.relative_humidity_percent, 100),
            Property::ActualSpeed => measurement(observations.actual_speed_rpm, 2000),
        }
    }

    fn write_numeric(&mut self, siid: u16, piid: u16, value: Value) -> Result<(), i32> {
        // CA4 0017 rejects writes to 2:3 even though a read has no
        // value. Its function is unknown. Never change a setting here.
        if (self.revision, siid, piid) == (Some(Revision::Ca4V17), 2, 3) {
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
            Property::TargetHumidity => self.target_humidity = integer_in(value, 30, 80)?,
            Property::Dry => self.dry_enabled = boolean(value)?,
            Property::Alarm => self.alarm_enabled = boolean(value)?,
            Property::Brightness => self.brightness = integer_in(value, 0, 2)?,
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

#[cfg(test)]
mod tests {
    use smartmi_link::{Dialect, Model};

    use super::*;
    use crate::{Demand, Observations};

    #[test]
    fn power_transitions_preserve_humidity_target_and_selected_level() {
        let mut unit = Humidifier::default();
        assert_eq!(unit.demand(), Demand::Off);

        assert_eq!(unit.write_numeric(2, 6, Value::Int(65)), Ok(()));
        assert_eq!(unit.demand(), Demand::Off);
        assert_eq!(unit.write_numeric(2, 1, Value::Bool(true)), Ok(()));
        assert_eq!(unit.demand(), Demand::Automatic { target_percent: 65 });

        assert_eq!(unit.write_numeric(2, 5, Value::Int(3)), Ok(()));
        assert_eq!(unit.demand(), Demand::Manual(FanLevel::Three));
        assert_eq!(unit.write_numeric(2, 1, Value::Bool(false)), Ok(()));
        assert_eq!(unit.demand(), Demand::Off);
        assert_eq!(unit.write_numeric(2, 1, Value::Bool(true)), Ok(()));
        assert_eq!(unit.demand(), Demand::Manual(FanLevel::Three));
        assert_eq!(unit.read_numeric(2, 6), Ok(Value::Int(65)));
    }

    #[test]
    fn sht3x_temperatures_round_independently_and_clear_together() {
        let mut unit = Humidifier::default();
        for (raw, celsius, fahrenheit) in [
            (0x0751, -400, -400),
            (0x1000, -341, -293),
            (0x4000, -12, 298),
            (0x4c00, 70, 445),
            (0x5c00, 179, 642),
            (0xf8ae, 1250, 2570),
        ] {
            unit.observe_sht3x(Observations::default(), raw);
            assert_eq!(unit.read_numeric(3, 7), Ok(Value::DecimalTenths(celsius)));
            assert_eq!(
                unit.read_numeric(3, 8),
                Ok(Value::DecimalTenths(fahrenheit))
            );
        }

        // A host supplying only rounded Celsius cannot provide the extra precision.
        unit.observe(Observations {
            temperature_tenths_celsius: Some(70),
            ..Observations::default()
        });
        assert_eq!(unit.read_numeric(3, 8), Ok(Value::DecimalTenths(446)));

        // The two words adjacent to the allowed range would round to its endpoints.
        for raw in [0x0750, 0xf8af, u16::MAX] {
            unit.observe_sht3x(Observations::default(), raw);
            assert_eq!(unit.read_numeric(3, 7), Err(FAILED));
            assert_eq!(unit.read_numeric(3, 8), Err(FAILED));
        }
    }

    #[test]
    fn both_temperature_units_follow_the_same_observation() {
        let mut unit = Humidifier::default();
        for (celsius, fahrenheit) in [(-400, -400), (-3, 315), (0, 320), (251, 772), (1250, 2570)] {
            unit.observe(Observations {
                temperature_tenths_celsius: Some(celsius),
                ..Observations::default()
            });
            assert_eq!(
                unit.read_numeric(3, 8),
                Ok(Value::DecimalTenths(fahrenheit))
            );
            assert_eq!(unit.write_numeric(3, 8, Value::Int(0)), Err(NOT_WRITABLE));
            assert_eq!(unit.read_numeric(3, 7), Ok(Value::DecimalTenths(celsius)));
        }
        unit.observe(Observations::default());
        assert_eq!(unit.read_numeric(3, 8), Err(FAILED));
    }

    #[test]
    fn settings_can_be_read_back_without_changing_other_properties() {
        let mut unit = Humidifier::default();
        for (siid, piid, value) in [
            (2, 8, Value::Bool(true)),
            (4, 1, Value::Bool(true)),
            (5, 2, Value::Int(2)),
            (6, 1, Value::Bool(true)),
            (7, 5, Value::Bool(true)),
        ] {
            assert_eq!(unit.write_numeric(siid, piid, value), Ok(()));
            assert_eq!(unit.read_numeric(siid, piid), Ok(value));
        }
        assert_eq!(unit.demand(), Demand::Off);
        assert_eq!(unit.read_numeric(2, 1), Ok(Value::Bool(false)));
    }

    #[test]
    fn wrong_types_and_out_of_range_writes_leave_settings_intact() {
        let mut unit = Humidifier::default();
        let initial = unit;
        for (siid, piid, value) in [
            (2, 1, Value::Int(1)),
            (2, 5, Value::Int(-1)),
            (2, 5, Value::Int(4)),
            (2, 6, Value::Int(29)),
            (2, 6, Value::Int(81)),
            (5, 2, Value::Int(3)),
        ] {
            assert_eq!(unit.write_numeric(siid, piid, value), Err(BAD_VALUE));
            assert_eq!(unit, initial);
        }
        assert_eq!(unit.write_numeric(2, 6, Value::Int(30)), Ok(()));
        assert_eq!(unit.write_numeric(2, 6, Value::Int(80)), Ok(()));
    }

    #[test]
    fn observations_report_raw_water_level_and_fractional_temperature() {
        let mut unit = Humidifier::default();
        unit.observe(Observations {
            fault_code: Some(0),
            water_level: Some(128),
            temperature_tenths_celsius: Some(-23),
            relative_humidity_percent: Some(42),
            actual_speed_rpm: Some(320),
            auxiliary: None,
        });
        assert_eq!(unit.read_numeric(2, 2), Ok(Value::Int(0)));
        assert_eq!(unit.read_numeric(2, 7), Ok(Value::Int(128)));
        assert_eq!(unit.read_numeric(3, 7), Ok(Value::DecimalTenths(-23)));
        assert_eq!(unit.read_numeric(3, 9), Ok(Value::Int(42)));
        assert_eq!(unit.read_numeric(7, 1), Ok(Value::Int(320)));
        assert_eq!(unit.write_numeric(2, 7, Value::Int(30)), Err(NOT_WRITABLE));
        assert_eq!(unit.read_numeric(2, 7), Ok(Value::Int(128)));
    }

    #[test]
    fn missing_and_out_of_range_observations_are_unavailable() {
        let mut unit = Humidifier::default();
        assert_eq!(unit.read_numeric(2, 7), Err(FAILED));

        unit.observe(Observations {
            water_level: Some(0),
            ..Observations::default()
        });
        assert_eq!(unit.read_numeric(2, 7), Ok(Value::Int(0)));

        unit.observe(Observations {
            water_level: Some(129),
            relative_humidity_percent: Some(101),
            temperature_tenths_celsius: Some(-401),
            fault_code: Some(16),
            actual_speed_rpm: Some(2001),
            auxiliary: None,
        });
        for (siid, piid) in [(2, 2), (2, 7), (3, 7), (3, 9), (7, 1)] {
            assert_eq!(unit.read_numeric(siid, piid), Err(FAILED));
        }
    }

    #[test]
    fn unrelated_and_unimplemented_properties_are_unknown() {
        let mut unit = Humidifier::default();
        assert_eq!(unit.read_numeric(91, 1), Err(NOT_FOUND));
        assert_eq!(unit.write_numeric(91, 1, Value::Int(0)), Err(UNKNOWN));
        assert_eq!(unit.read_numeric(2, 12), Err(NOT_FOUND));
        assert_eq!(unit.write_numeric(2, 12, Value::Int(300)), Err(UNKNOWN));
    }

    #[test]
    fn raw_reference_fields_never_set_speed_and_empty_water_rejects_level() {
        let mut unit = Humidifier::default();
        assert_eq!(unit.read_numeric(2, 11), Err(FAILED));
        unit.observe(Observations {
            water_level: Some(0),
            auxiliary: Some([0, 0, 200]),
            ..Observations::default()
        });
        assert_eq!(unit.read_numeric(2, 11), Ok(Value::Int(200)));
        for value in [199, 200, 201, 300, 1000, 2000, 2001] {
            assert_eq!(
                unit.write_numeric(2, 11, Value::Int(value)),
                Err(NOT_WRITABLE)
            );
        }
        for level in 0..=4 {
            assert_eq!(
                unit.write_numeric(2, 5, Value::Int(level)),
                Err(NOT_WRITABLE)
            );
        }
        assert_eq!(unit.read_numeric(2, 5), Ok(Value::Int(0)));
        assert_eq!(unit.demand(), Demand::Off);
    }

    #[test]
    fn board_uses_numeric_dialect_for_the_exact_humidifier_model() {
        let model = humidifier_boards::CA4.model;
        assert_eq!(model, Model::Ca4);
        assert_eq!(model.id(), "zhimi.humidifier.ca4");
        assert_eq!(model.dialect(), Dialect::Numeric);
    }
}
