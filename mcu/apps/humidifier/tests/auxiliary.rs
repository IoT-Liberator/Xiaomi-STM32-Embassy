//! Revision-specific startup values and independent raw observations.

use humidifier::products::ca4::PRODUCT as CA4;
use humidifier::{Humidifier, Observations};
use smartmi_link::{Properties, Value, code::FAILED};

fn expect_fields(unit: &Humidifier, first: Option<i32>, second: Option<i32>) {
    assert_eq!(
        unit.read_numeric(2, 10),
        first.map(Value::Int).ok_or(FAILED)
    );
    assert_eq!(
        unit.read_numeric(2, 11),
        second.map(Value::Int).ok_or(FAILED)
    );
}

#[test]
fn only_the_observed_revision_has_startup_values_and_neither_implies_rotation() {
    expect_fields(&Humidifier::new(&CA4), None, None);
    let foreign = fan::products::za5::PRODUCT
        .protocol
        .reference("0024")
        .unwrap();
    assert!(Humidifier::for_revision(&CA4, foreign).is_none());

    let mut unit = Humidifier::for_revision(&CA4, CA4.protocol.reference("0017").unwrap()).unwrap();
    expect_fields(&unit, Some(0), Some(200));
    assert_eq!(unit.read_numeric(7, 1), Err(FAILED));

    unit.observe(Observations {
        actual_speed_rpm: Some(743),
        ..Observations::default()
    });
    expect_fields(&unit, Some(0), Some(200));
    assert_eq!(unit.read_numeric(7, 1), Ok(Value::Int(743)));
}

#[test]
fn generic_word_fixtures_keep_their_full_width_while_v17_checks_the_byte() {
    let snapshot = Observations {
        auxiliary: Some([u16::MAX; 3]),
        ..Observations::default()
    };
    let mut generic = Humidifier::new(&CA4);
    generic.observe(snapshot);
    expect_fields(&generic, Some(65_535), Some(65_535));

    let mut unit = Humidifier::for_revision(&CA4, CA4.protocol.reference("0017").unwrap()).unwrap();
    unit.observe(snapshot);
    expect_fields(&unit, None, Some(65_535));
    assert_eq!(unit.read_numeric(2, 9), Ok(Value::Int(0)));
}

#[test]
fn explicit_absence_lasts_until_a_new_snapshot_or_restart() {
    let mut unit = Humidifier::for_revision(&CA4, CA4.protocol.reference("0017").unwrap()).unwrap();
    let initial = unit.settings();
    unit.override_auxiliary(Some(u8::MAX), None);
    expect_fields(&unit, Some(255), None);
    unit.observe_sht3x(Observations::default(), 0x6666);
    expect_fields(&unit, Some(0), Some(200));

    unit.override_auxiliary(None, Some(201));
    expect_fields(&unit, None, Some(201));
    assert_eq!(unit.settings(), initial);
    assert!(unit.restore_settings(initial));
    expect_fields(&unit, Some(0), Some(200));
}

#[test]
fn unavailable_property_has_a_revision_specific_write_status_only() {
    let mut unit = Humidifier::for_revision(&CA4, CA4.protocol.reference("0017").unwrap()).unwrap();
    let initial = unit;
    for value in [Value::Bool(true), Value::Int(1), Value::Int(99)] {
        assert_eq!(unit.write_numeric(2, 3, value), Err(-4002));
        assert_eq!(unit.read_numeric(2, 3), Err(-4001));
        assert_eq!(unit.write_numeric(99, 99, value), Err(-4003));
        assert_eq!(Humidifier::new(&CA4).write_numeric(2, 3, value), Err(-4003));
        assert_eq!(unit, initial);
    }
}
