//! Numeric property contracts exercised through the application API.
use humidifier::{Demand, FanLevel, Humidifier, Observations, products::ca4::PRODUCT as CA4};
use smartmi_link::{
    Dialect, Properties, Value,
    code::{BAD_VALUE, FAILED, NOT_FOUND, NOT_WRITABLE, UNKNOWN},
};

#[test]
fn power_transitions_preserve_humidity_target_and_selected_level() {
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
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
    let mut unit = Humidifier::new(&CA4);
    assert_eq!(unit.read_numeric(91, 1), Err(NOT_FOUND));
    assert_eq!(unit.write_numeric(91, 1, Value::Int(0)), Err(UNKNOWN));
    assert_eq!(unit.read_numeric(2, 12), Err(NOT_FOUND));
    assert_eq!(unit.write_numeric(2, 12, Value::Int(300)), Err(UNKNOWN));
}

#[test]
fn raw_reference_fields_never_set_speed_and_empty_water_rejects_level() {
    let mut unit = Humidifier::new(&CA4);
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
fn product_has_numeric_dialect_and_exact_humidifier_identity() {
    let protocol = Humidifier::new(&CA4).protocol();
    assert_eq!(protocol.model, "zhimi.humidifier.ca4");
    assert_eq!(protocol.dialect, Dialect::Numeric);
    assert_eq!(protocol.revisions.len(), 1);
    assert_eq!(protocol.revisions[0].version, "0017");
}
