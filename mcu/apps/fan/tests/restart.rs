//! Simulated cold starts, including the distinction between resuming an
//! exact speed and selecting its nearest gear preset.

use fan::products::{za3::PRODUCT as ZA3, za4::PRODUCT as ZA4, za5::PRODUCT as ZA5};
use fan::{Climate, Demand, Fan, Mode, Oscillation, PanelAction, Speed};
use smartmi_link::{Properties, Value, code};

#[test]
fn legacy_cold_start_hides_the_gear_until_first_power_on() {
    for (product, revision) in [
        (&ZA3, ZA3.protocol.reference("0013").unwrap()),
        (&ZA4, ZA4.protocol.reference("0013").unwrap()),
        (&ZA4, ZA4.protocol.reference("0014").unwrap()),
    ] {
        let mut unit = Fan::new(product);
        for (name, value) in [
            ("fan_level", Value::Int(3)),
            ("speed_level", Value::Int(63)),
            ("mode", Value::Text("natural")),
            ("angle", Value::Int(62)),
            ("child_lock", Value::Text("on")),
            ("buzzer", Value::Int(0)),
            ("led_b", Value::Int(2)),
            ("poweroff_time", Value::Int(30)),
        ] {
            unit.write_legacy(name, value).unwrap();
        }
        let bytes = unit.settings();
        assert_eq!(bytes, [1, 63, 1, 1, 62, 2, 0, 0]);
        assert!(unit.restore_settings_for(revision, bytes));

        assert_eq!(unit.demand(), Demand::Off);
        for (name, expected) in [
            ("power", Value::Text("off")),
            ("fan_level", Value::Int(0)),
            ("speed_level", Value::Int(63)),
            ("natural_level", Value::Int(63)),
            ("mode", Value::Text("natural")),
            ("angle_enable", Value::Text("on")),
            ("angle", Value::Int(62)),
            ("child_lock", Value::Text("off")),
            ("buzzer", Value::Int(0)),
            ("led_b", Value::Int(2)),
            ("poweroff_time", Value::Int(0)),
        ] {
            assert_eq!(unit.read_legacy(name), Ok(expected), "{revision:?} {name}");
        }
        assert_eq!(unit.settings(), bytes);
        unit.write_legacy("power", Value::Text("on")).unwrap();
        assert_eq!(unit.read_legacy("fan_level"), Ok(Value::Int(3)));
        assert_eq!(
            unit.demand(),
            Demand::On {
                mode: Mode::Natural,
                speed: Speed::Percent(63),
                oscillation: Oscillation::Enabled {
                    angle_degrees: Some(62)
                }
            }
        );
        // An ordinary OFF after using the fan keeps its gear visible.
        unit.write_legacy("power", Value::Text("off")).unwrap();
        assert_eq!(unit.read_legacy("fan_level"), Ok(Value::Int(3)));
    }
}

#[test]
fn legacy_buzzer_level_one_is_rewritten_on_boot() {
    for product in [&ZA3, &ZA4] {
        let mut unit = Fan::new(product);
        for (saved, restored) in [(0, 0), (1, 2), (2, 2)] {
            unit.write_legacy("buzzer", Value::Int(saved)).unwrap();
            assert!(unit.restore_settings(unit.settings()));
            assert_eq!(unit.read_legacy("buzzer"), Ok(Value::Int(restored)));
        }
    }
}

#[test]
fn only_za5_0018_retains_the_lock_after_a_running_interruption() {
    for (revision, locked) in [
        (ZA5.protocol.reference("0018").unwrap(), true),
        (ZA5.protocol.reference("0024").unwrap(), false),
    ] {
        let mut unit = Fan::new(&ZA5);
        for (s, p, value) in [
            (6, 8, Value::Int(63)),
            (2, 7, Value::Int(0)),
            (2, 5, Value::Int(62)),
            (3, 1, Value::Bool(true)),
            (4, 3, Value::Int(42)),
            (5, 1, Value::Bool(false)),
            (2, 10, Value::Int(30)),
        ] {
            unit.write_numeric(s, p, value).unwrap();
        }
        unit.observe_climate(Climate::new(206, 59));
        let bytes = unit.settings();
        assert_eq!(bytes, [1, 63, 1, 1, 62, 42, 0, 1]);
        assert!(unit.restore_settings_for(revision, bytes));
        assert_eq!(unit.demand(), Demand::Off);
        for (s, p, expected) in [
            (2, 1, Value::Bool(false)),
            (2, 2, Value::Int(3)),
            (2, 3, Value::Bool(true)),
            (2, 5, Value::Int(62)),
            (2, 7, Value::Int(0)),
            (2, 10, Value::Int(0)),
            (6, 8, Value::Int(63)),
            (3, 1, Value::Bool(locked)),
            (4, 3, Value::Int(42)),
            (5, 1, Value::Bool(false)),
        ] {
            assert_eq!(
                unit.read_numeric(s, p),
                Ok(expected),
                "{revision:?} {s}:{p}"
            );
        }
        for property in [1, 7] {
            assert_eq!(unit.read_numeric(7, property), Err(code::FAILED));
        }
        assert!(unit.restore_settings(bytes));
        assert_eq!(unit.read_numeric(3, 1), Ok(Value::Bool(false)));
    }
}

#[test]
fn za5_drops_the_lock_after_a_normal_or_timed_shutdown() {
    for revision in [
        ZA5.protocol.reference("0018").unwrap(),
        ZA5.protocol.reference("0024").unwrap(),
    ] {
        for timed in [true, false] {
            let mut fan = Fan::new(&ZA5);
            fan.write_numeric(2, 1, Value::Bool(true)).unwrap();
            fan.write_numeric(3, 1, Value::Bool(true)).unwrap();
            if timed {
                fan.write_numeric(2, 10, Value::Int(1)).unwrap();
                fan.elapse(1000);
            } else {
                fan.write_numeric(2, 1, Value::Bool(false)).unwrap();
            }
            assert_eq!(fan.demand(), Demand::Off);
            assert_eq!(fan.read_numeric(3, 1), Ok(Value::Bool(true)));
            assert!(fan.restore_settings_for(revision, fan.settings()));
            assert_eq!(fan.read_numeric(3, 1), Ok(Value::Bool(false)));
            assert_eq!(fan.demand(), Demand::Off);
        }
    }
}

#[test]
fn all_gears_and_percentages_resume_in_their_original_units() {
    for product in [&ZA3, &ZA4, &ZA5] {
        for speed in (1..=4)
            .map(Speed::Gear)
            .chain((1..=100).map(Speed::Percent))
        {
            let (kind, n) = match speed {
                Speed::Gear(n) => (0, n),
                Speed::Percent(n) => (1, n),
            };
            let mut fan = Fan::new(product);
            let record = [kind, n, 0, 0, 120, 0, 0, 0];
            assert!(fan.restore_settings(record));
            assert_eq!(fan.settings(), record);
            if product.protocol.dialect == smartmi_link::Dialect::Numeric {
                fan.write_numeric(2, 1, Value::Bool(true)).unwrap();
            } else {
                fan.write_legacy("power", Value::Text("on")).unwrap();
            }
            assert_eq!(
                fan.demand(),
                Demand::On {
                    mode: Mode::Straight,
                    speed,
                    oscillation: Oscillation::Off
                }
            );
        }
    }
}

#[test]
fn rejected_records_preserve_the_live_session() {
    for product in [&ZA3, &ZA4, &ZA5] {
        let mut fan = Fan::new(product);
        let numeric = product.protocol.dialect == smartmi_link::Dialect::Numeric;
        if numeric {
            fan.write_numeric(2, 2, Value::Int(3)).unwrap();
            fan.write_numeric(2, 10, Value::Int(8)).unwrap();
            fan.observe_climate(Climate::new(206, 59));
        } else {
            fan.write_legacy("fan_level", Value::Int(3)).unwrap();
            fan.write_legacy("poweroff_time", Value::Int(8)).unwrap();
        }
        let before = fan.settings();
        let demand = fan.demand();
        assert!(!fan.restore_settings_for(
            if numeric {
                ZA3.protocol.reference("0013").unwrap()
            } else {
                ZA5.protocol.reference("0024").unwrap()
            },
            before
        ));
        for (offset, bad) in [
            (0, 2),
            (1, 0),
            (1, 5),
            (2, 2),
            (3, 2),
            (4, 121),
            (5, if numeric { 101 } else { 3 }),
            (6, if numeric { 2 } else { 3 }),
            (7, if numeric { 2 } else { 1 }),
        ] {
            let mut record = [0, 2, 1, 1, 60, 1, 0, 0];
            record[offset] = bad;
            assert!(!fan.restore_settings(record), "{record:?}");
        }
        assert!(!fan.restore_settings([1, 101, 0, 0, 120, 0, 0, 0]));
        if numeric {
            assert!(!fan.restore_settings([1, 1, 0, 0, 29, 0, 0, 0]));
            assert_eq!(fan.read_numeric(7, 1), Ok(Value::Int(59)));
        }
        assert_eq!(fan.settings(), before);
        assert_eq!(fan.demand(), demand);
        fan.advance(8);
        assert_eq!(fan.demand(), Demand::Off);
    }
}

#[test]
fn missing_memory_starts_off_with_the_observed_fallback_preferences() {
    for product in [&ZA3, &ZA4] {
        let mut unit = Fan::new(product);
        assert_eq!(unit.settings(), [0, 1, 0, 0, 120, 0, 2, 0]);
        unit.write_legacy("fan_level", Value::Int(3)).unwrap();
        unit.start_without_storage();
        assert_eq!(unit.demand(), Demand::Off);
        assert_eq!(unit.settings(), [0, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(unit.read_legacy("fan_level"), Ok(Value::Int(0)));
        unit.write_legacy("power", Value::Text("on")).unwrap();
        unit.write_legacy("power", Value::Text("off")).unwrap();
        assert_eq!(unit.read_legacy("angle"), Ok(Value::Int(0)));
        assert_eq!(unit.read_legacy("buzzer"), Ok(Value::Int(0)));
    }

    let mut unit = Fan::new(&ZA5);
    assert_eq!(unit.settings(), [0, 1, 0, 0, 120, 100, 1, 0]);
    unit.write_numeric(2, 1, Value::Bool(true)).unwrap();
    unit.write_numeric(3, 1, Value::Bool(true)).unwrap();
    unit.write_numeric(2, 10, Value::Int(45)).unwrap();
    unit.observe_climate(Climate::new(210, 62));
    unit.start_without_storage();
    assert_eq!(unit.demand(), Demand::Off);
    assert_eq!(unit.settings(), [0, 1, 1, 0, 120, 0, 0, 0]);
    assert_eq!(unit.read_numeric(2, 10), Ok(Value::Int(0)));
    assert_eq!(unit.read_numeric(3, 1), Ok(Value::Bool(false)));
    assert_eq!(unit.read_numeric(7, 1), Err(code::FAILED));
    assert_eq!(unit.read_numeric(7, 7), Err(code::FAILED));
}

#[test]
fn za5_local_speed_advances_from_the_active_percentage_range() {
    for (percent, next) in [
        (23, 35),
        (27, 35),
        (28, 74),
        (54, 74),
        (55, 100),
        (63, 100),
        (80, 100),
        (81, 1),
        (91, 1),
    ] {
        let mut unit = Fan::new(&ZA5);
        unit.write_numeric(6, 8, Value::Int(percent)).unwrap();
        unit.write_numeric(2, 5, Value::Int(64)).unwrap();
        assert!(unit.panel(PanelAction::Speed).is_some());
        assert_eq!(unit.read_numeric(6, 8), Ok(Value::Int(next)));
        assert!(unit.panel(PanelAction::Stop).is_some());
        assert_eq!(unit.demand(), Demand::Off);
        assert_eq!(unit.read_numeric(2, 3), Ok(Value::Bool(true)));
        assert_eq!(unit.read_numeric(2, 5), Ok(Value::Int(64)));
        assert_eq!(unit.read_numeric(6, 8), Ok(Value::Int(next)));
    }
}
