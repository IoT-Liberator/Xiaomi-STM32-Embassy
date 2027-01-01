//! Settings observed with a fresh simulated EEPROM. No motor feedback is modeled.

use fan::products::{za3::PRODUCT as ZA3, za4::PRODUCT as ZA4, za5::PRODUCT as ZA5};
use fan::{Demand, Fan, Mode, Oscillation, Speed};
use smartmi_link::{Properties, Value, code};

#[test]
fn legacy_panel_settings_work_while_off_and_reject_bad_levels() {
    for profile in [&ZA3, &ZA4] {
        let mut fan = Fan::new(profile);
        for name in ["led_b", "buzzer"] {
            for value in [1, 0, 2] {
                fan.write_legacy(name, Value::Int(value)).unwrap();
                assert_eq!(fan.read_legacy(name), Ok(Value::Int(value)));
            }
            for bad in [Value::Int(-1), Value::Int(3), Value::Bool(true)] {
                assert_eq!(fan.write_legacy(name, bad), Err(code::BAD_VALUE));
                assert_eq!(fan.read_legacy(name), Ok(Value::Int(2)));
            }
        }
        fan.write_legacy("child_lock", Value::Text("on")).unwrap();
        assert_eq!(fan.read_legacy("child_lock"), Ok(Value::Text("on")));
        for (name, value) in [
            ("speed_level", Value::Int(45)),
            ("natural_level", Value::Int(1)),
            ("angle_enable", Value::Text("on")),
            ("angle", Value::Int(90)),
            ("mode", Value::Text("natural")),
            ("poweroff_time", Value::Int(30)),
        ] {
            assert_eq!(
                fan.write_legacy(name, value),
                Err(code::POWER_OFF),
                "{name}"
            );
        }
        assert_eq!(fan.demand(), Demand::Off);
        assert_eq!(fan.read_legacy("fan_level"), Ok(Value::Int(0)));
        assert_eq!(fan.read_legacy("angle"), Ok(Value::Int(120)));
    }
}

#[test]
fn only_valid_speed_requests_can_turn_on_an_idle_fan() {
    for profile in [&ZA3, &ZA4] {
        let mut fan = Fan::new(profile);
        for level in [0, 5] {
            assert_eq!(
                fan.write_legacy("fan_level", Value::Int(level)),
                Err(code::BAD_VALUE)
            );
            assert_eq!(fan.demand(), Demand::Off);
        }
        fan.write_legacy("fan_level", Value::Int(3)).unwrap();
        assert_eq!(
            fan.demand(),
            Demand::On {
                mode: Mode::Straight,
                speed: Speed::Gear(3),
                oscillation: Oscillation::Off,
            }
        );
        fan.write_legacy("power", Value::Text("off")).unwrap();
        assert_eq!(fan.read_legacy("fan_level"), Ok(Value::Int(3)));
        assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(74)));
    }

    let mut fan = Fan::new(&ZA5);
    for (service, property, invalid) in [(2, 2, 0), (2, 2, 5), (6, 8, 0), (6, 8, 101)] {
        assert_eq!(
            fan.write_numeric(service, property, Value::Int(invalid)),
            Err(code::BAD_VALUE)
        );
        assert_eq!(fan.demand(), Demand::Off);
    }
    for (property, value) in [
        (3, Value::Bool(true)),
        (5, Value::Int(60)),
        (7, Value::Int(0)),
        (10, Value::Int(30)),
    ] {
        assert_eq!(fan.write_numeric(2, property, value), Err(code::FAILED));
    }
    assert_eq!(fan.demand(), Demand::Off);
    fan.write_numeric(6, 8, Value::Int(50)).unwrap();
    assert_eq!(
        fan.demand(),
        Demand::On {
            mode: Mode::Straight,
            speed: Speed::Percent(50),
            oscillation: Oscillation::Off,
        }
    );
}

#[test]
fn gear_presets_round_trip_in_both_modes() {
    for (gear, percent) in [(1, 1), (2, 35), (3, 74), (4, 100)] {
        for profile in [&ZA3, &ZA4] {
            let mut fan = Fan::new(profile);
            fan.write_legacy("fan_level", Value::Int(gear)).unwrap();
            assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(percent)));
            assert_eq!(fan.read_legacy("natural_level"), Ok(Value::Int(0)));
            fan.write_legacy("natural_level", Value::Int(56)).unwrap();
            fan.write_legacy("fan_level", Value::Int(gear)).unwrap();
            assert_eq!(fan.read_legacy("fan_level"), Ok(Value::Int(gear)));
            assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(percent)));
            assert_eq!(fan.read_legacy("natural_level"), Ok(Value::Int(percent)));
        }
        let mut fan = Fan::new(&ZA5);
        fan.write_numeric(2, 2, Value::Int(gear)).unwrap();
        assert_eq!(fan.read_numeric(6, 8), Ok(Value::Int(percent)));
        fan.write_numeric(2, 7, Value::Int(0)).unwrap();
        fan.write_numeric(6, 8, Value::Int(56)).unwrap();
        fan.write_numeric(2, 2, Value::Int(gear)).unwrap();
        assert_eq!(fan.read_numeric(2, 7), Ok(Value::Int(0)));
        assert_eq!(fan.read_numeric(2, 2), Ok(Value::Int(gear)));
        assert_eq!(fan.read_numeric(6, 8), Ok(Value::Int(percent)));
    }
}

#[test]
fn every_percentage_is_preserved_in_its_reported_gear() {
    for (gear, range) in [(1, 1..=27), (2, 28..=54), (3, 55..=80), (4, 81..=100)] {
        for percent in range {
            for profile in [&ZA3, &ZA4] {
                let mut fan = Fan::new(profile);
                fan.write_legacy("power", Value::Text("on")).unwrap();
                fan.write_legacy("speed_level", Value::Int(percent))
                    .unwrap();
                assert_eq!(fan.read_legacy("fan_level"), Ok(Value::Int(gear)));
                assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(percent)));
            }
            let mut fan = Fan::new(&ZA5);
            fan.write_numeric(6, 8, Value::Int(percent)).unwrap();
            assert_eq!(fan.read_numeric(2, 2), Ok(Value::Int(gear)));
            assert_eq!(fan.read_numeric(6, 8), Ok(Value::Int(percent)));
        }
    }
}
