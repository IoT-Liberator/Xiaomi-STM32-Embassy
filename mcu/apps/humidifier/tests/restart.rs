//! CA4 settings survive simulated power loss independently of sensor data.

use humidifier::products::ca4::PRODUCT as CA4;
use humidifier::{Demand, Humidifier, Observations};
use smartmi_link::{Properties, Value};

fn running() -> Humidifier {
    let mut unit = Humidifier::new(&CA4);
    unit.observe(Observations {
        water_level: Some(31),
        actual_speed_rpm: Some(570),
        temperature_tenths_celsius: Some(206),
        relative_humidity_percent: Some(59),
        ..Observations::default()
    });
    for (s, p, value) in [
        (2, 1, Value::Bool(true)),
        (2, 5, Value::Int(2)),
        (6, 1, Value::Bool(true)),
        (7, 5, Value::Bool(true)),
    ] {
        unit.write_numeric(s, p, value).unwrap();
    }
    unit
}

#[test]
fn preferences_round_trip_without_starting_a_cycle() {
    for target in 30..=80 {
        for brightness in 0..=2 {
            for (dry, alarm) in [(true, true), (false, true), (true, false), (false, false)] {
                let mut unit = running();
                for (s, p, value) in [
                    (2, 6, Value::Int(target)),
                    (2, 8, Value::Bool(dry)),
                    (4, 1, Value::Bool(alarm)),
                    (5, 2, Value::Int(brightness)),
                ] {
                    unit.write_numeric(s, p, value).unwrap();
                }
                let bytes = unit.settings();
                assert_eq!(
                    bytes,
                    [
                        target as u8,
                        brightness as u8,
                        dry as u8,
                        alarm as u8,
                        0,
                        0,
                        0,
                        0
                    ]
                );
                assert!(unit.restore_settings(bytes));
                assert_eq!(unit.settings(), bytes);
                assert_eq!(unit.demand(), Demand::Off);
                for (s, p, expected) in [
                    (2, 1, Value::Bool(false)),
                    (2, 5, Value::Int(0)),
                    (2, 6, Value::Int(target)),
                    (2, 8, Value::Bool(dry)),
                    (4, 1, Value::Bool(alarm)),
                    (5, 2, Value::Int(brightness)),
                    (6, 1, Value::Bool(false)),
                    (7, 5, Value::Bool(false)),
                ] {
                    assert_eq!(unit.read_numeric(s, p), Ok(expected));
                }
                for (s, p) in [(2, 7), (3, 7), (3, 9), (7, 1)] {
                    assert_eq!(
                        unit.read_numeric(s, p),
                        Humidifier::new(&CA4).read_numeric(s, p)
                    );
                }
            }
        }
    }
}

#[test]
fn invalid_bytes_cannot_partially_replace_live_preferences() {
    let before = running();
    for (offset, bad) in [
        (0, 29),
        (0, 81),
        (1, 3),
        (2, 2),
        (3, 2),
        (4, 1),
        (5, 1),
        (6, 1),
        (7, 1),
        (7, 0x80), // A zero time must have the untagged encoding.
    ] {
        let mut unit = before;
        let mut record = [55, 1, 1, 1, 0, 0, 0, 0];
        record[offset] = bad;
        assert!(!unit.restore_settings(record));
        assert_eq!(unit, before);
    }
}

#[test]
fn only_ca4_0017_uses_the_observed_initial_preferences() {
    let generic = Humidifier::new(&CA4).settings();
    assert_eq!(generic, [50, 0, 0, 0, 0, 0, 0, 0]);
    let foreign = fan::products::za5::PRODUCT
        .protocol
        .reference("0024")
        .unwrap();
    assert!(Humidifier::for_revision(&CA4, foreign).is_none());

    let mut unit = Humidifier::for_revision(&CA4, CA4.protocol.reference("0017").unwrap()).unwrap();
    assert_eq!(unit.settings(), [70, 2, 1, 1, 0, 0, 0, 0]);
    assert_eq!(unit.demand(), Demand::Off);
    assert_eq!(unit.read_numeric(2, 5), Ok(Value::Int(0)));
    assert_eq!(unit.read_numeric(6, 1), Ok(Value::Bool(false)));

    // Invalid storage cannot overwrite the initial state. A complete valid
    // record takes precedence, including explicit zero and false preferences.
    let before = unit;
    assert!(!unit.restore_settings([29, 1, 0, 0, 0, 0, 0, 0]));
    assert_eq!(unit, before);
    assert!(unit.restore_settings(generic));
    assert_eq!(unit.settings(), generic);
    assert_eq!(unit.demand(), Demand::Off);
    assert_eq!(unit.read_numeric(2, 11), Ok(Value::Int(200)));
}
