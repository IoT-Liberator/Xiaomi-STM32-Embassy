//! Host fixtures for Smartmi fan UART and application state.

use fan::products::{za3::PRODUCT as ZA3, za4::PRODUCT as ZA4, za5::PRODUCT as ZA5};
use fan::{Climate, Demand, Fan, Mode, Oscillation, Speed};
use smartmi_link::{Frame, Link, Properties, Value, code};

fn receive(link: &mut Link, fan: &mut Fan, now_ms: u64, bytes: &[u8]) -> Option<Frame> {
    let mut response = None;
    for &byte in bytes {
        if let Some(frame) = link.receive(byte, now_ms, fan) {
            assert!(response.replace(frame).is_none());
        }
    }
    response
}

#[test]
fn legacy_command_round_trips_select_the_exact_model() {
    for (product, announcement) in [
        (&ZA3, b"model zhimi.fan.za3\r"),
        (&ZA4, b"model zhimi.fan.za4\r"),
    ] {
        let mut fan = Fan::new(product);
        let mut link = Link::new(fan.protocol());
        assert_eq!(link.poll(0).unwrap().as_bytes(), announcement);
        assert!(receive(&mut link, &mut fan, 1, b"ok\r").is_none());
        for (now_ms, command, expected) in [
            (
                201,
                &b"down set_angle 999\r"[..],
                &b"error \"device_poweroff\" -6011\r"[..],
            ),
            (
                403,
                &b"down set_power \"on\"\r"[..],
                &b"result \"ok\"\r"[..],
            ),
            (
                605,
                &b"down set_speed_level 49\r"[..],
                &b"result \"ok\"\r"[..],
            ),
            (
                807,
                &b"down get_prop \"power\",\"speed_level\",\"battery\"\r"[..],
                &b"result \"on\",49,\"null\"\r"[..],
            ),
        ] {
            assert_eq!(link.poll(now_ms).unwrap().as_bytes(), b"get_down\r");
            assert_eq!(
                receive(&mut link, &mut fan, now_ms + 1, command)
                    .unwrap()
                    .as_bytes(),
                expected,
            );
            assert!(receive(&mut link, &mut fan, now_ms + 2, b"ok\r").is_none());
        }
        assert_eq!(
            fan.demand(),
            Demand::On {
                mode: Mode::Straight,
                speed: Speed::Percent(49),
                oscillation: Oscillation::Off,
            },
        );
    }
}

#[test]
fn legacy_natural_level_replaces_the_speed_until_the_next_speed_request() {
    let mut fan = Fan::new(&ZA3);
    fan.write_legacy("power", Value::Text("on")).unwrap();
    fan.write_legacy("speed_level", Value::Int(60)).unwrap();
    fan.write_legacy("mode", Value::Text("natural")).unwrap();
    assert_eq!(fan.read_legacy("natural_level"), Ok(Value::Int(60)));
    assert_eq!(
        fan.write_legacy("speed_level", Value::Int(0)),
        Err(code::BAD_VALUE)
    );
    assert_eq!(fan.read_legacy("natural_level"), Ok(Value::Int(60)));
    fan.write_legacy("natural_level", Value::Int(40)).unwrap();
    assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(40)));
    fan.write_legacy("natural_level", Value::Int(0)).unwrap();
    assert_eq!(fan.read_legacy("mode"), Ok(Value::Text("normal")));
    assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(40)));
    fan.write_legacy("mode", Value::Text("natural")).unwrap();
    fan.write_legacy("natural_level", Value::Int(40)).unwrap();
    fan.write_legacy("mode", Value::Text("normal")).unwrap();
    assert_eq!(fan.read_legacy("speed_level"), Ok(Value::Int(40)));
    fan.write_legacy("natural_level", Value::Int(60)).unwrap();
    fan.write_legacy("speed_level", Value::Int(20)).unwrap();
    assert_eq!(fan.read_legacy("natural_level"), Ok(Value::Int(0)));
}

#[test]
fn legacy_angle_enables_oscillation_and_rejects_malformed_values() {
    let mut fan = Fan::new(&ZA3);
    assert_eq!(
        fan.write_legacy("power", Value::Int(1)),
        Err(code::BAD_VALUE)
    );
    assert_eq!(fan.demand(), Demand::Off);
    fan.write_legacy("power", Value::Text("on")).unwrap();
    fan.write_legacy("angle", Value::Int(7)).unwrap();
    assert_eq!(
        fan.write_legacy("angle", Value::Int(121)),
        Err(code::BAD_VALUE)
    );
    assert_eq!(
        fan.demand(),
        Demand::On {
            mode: Mode::Straight,
            speed: Speed::Gear(1),
            oscillation: Oscillation::Enabled {
                angle_degrees: Some(7)
            },
        },
    );
    assert_eq!(fan.read_numeric(2, 1), Err(code::NOT_FOUND));
    assert_eq!(
        fan.write_legacy("move", Value::Text("left")),
        Err(code::UNKNOWN)
    );
}

#[test]
fn za5_angle_enables_swing_and_percentage_preserves_natural_mode() {
    let mut fan = Fan::new(&ZA5);
    let mut link = Link::new(fan.protocol());
    assert_eq!(link.poll(0).unwrap().as_bytes(), b"model zhimi.fan.za5\r");
    assert!(receive(&mut link, &mut fan, 1, b"ok\r").is_none());
    assert_eq!(link.poll(201).unwrap().as_bytes(), b"get_down\r");
    assert_eq!(
        receive(
            &mut link,
            &mut fan,
            202,
            b"down set_properties 2 1 true 2 5 90 2 7 0 6 8 45\r",
        )
        .unwrap()
        .as_bytes(),
        b"result 2 1 0 2 5 0 2 7 0 6 8 0\r",
    );
    assert_eq!(
        fan.demand(),
        Demand::On {
            mode: Mode::Natural,
            speed: Speed::Percent(45),
            oscillation: Oscillation::Enabled {
                angle_degrees: Some(90)
            },
        },
    );
    assert_eq!(
        fan.write_numeric(2, 5, Value::Int(29)),
        Err(code::BAD_VALUE)
    );
    assert_eq!(fan.read_numeric(2, 5), Ok(Value::Int(90)));
    assert_eq!(fan.read_numeric(2, 2), Ok(Value::Int(2)));
    fan.write_numeric(2, 1, Value::Bool(false)).unwrap();
    assert_eq!(fan.demand(), Demand::Off);
    assert_eq!(fan.read_numeric(2, 3), Ok(Value::Bool(true)));
    assert_eq!(fan.read_numeric(2, 5), Ok(Value::Int(90)));
    fan.write_numeric(2, 1, Value::Bool(true)).unwrap();
    fan.write_numeric(2, 3, Value::Bool(false)).unwrap();
    assert_eq!(fan.read_numeric(2, 5), Ok(Value::Int(90)));
    assert_eq!(fan.read_numeric(2, 3), Ok(Value::Bool(false)));
    assert_eq!(fan.read_legacy("power"), Err(code::NOT_FOUND));
}

#[test]
fn za5_reports_supplied_climate_and_read_only_status() {
    let mut fan = Fan::new(&ZA5);
    assert_eq!(fan.read_numeric(7, 7), Err(code::FAILED));
    assert!(Climate::new(-301, 50).is_none());
    assert!(Climate::new(240, 101).is_none());
    fan.observe_climate(Climate::new(-5, 65));
    assert_eq!(fan.read_numeric(7, 1), Ok(Value::Int(65)));
    assert_eq!(fan.read_numeric(7, 7), Ok(Value::DecimalTenths(-5)));
    assert_eq!(
        fan.write_numeric(7, 1, Value::Int(55)),
        Err(code::NOT_WRITABLE)
    );
    fan.observe_climate(None);
    assert_eq!(fan.read_numeric(7, 1), Err(code::FAILED));
}

#[test]
fn za5_off_delay_shuts_off_the_simulated_demand() {
    let mut fan = Fan::new(&ZA5);
    fan.write_numeric(2, 1, Value::Bool(true)).unwrap();
    fan.write_numeric(2, 10, Value::Int(60)).unwrap();
    fan.advance(59);
    assert_eq!(fan.read_numeric(2, 1), Ok(Value::Bool(true)));
    assert_eq!(fan.read_numeric(2, 10), Ok(Value::Int(1)));
    fan.advance(50);
    assert_eq!(fan.demand(), Demand::Off);
    assert_eq!(fan.read_numeric(2, 10), Ok(Value::Int(0)));
    fan.write_numeric(2, 1, Value::Bool(true)).unwrap();
    fan.advance(u32::MAX);
    assert_eq!(fan.read_numeric(2, 1), Ok(Value::Bool(true)));
    assert_eq!(
        fan.write_numeric(2, 10, Value::Int(36_001)),
        Err(code::BAD_VALUE)
    );
}

#[test]
fn replacing_a_delay_starts_a_full_second_even_late_in_the_current_tick() {
    let mut fan = Fan::new(&ZA3);
    fan.write_legacy("power", Value::Text("on")).unwrap();
    fan.write_legacy("poweroff_time", Value::Int(i32::MAX))
        .unwrap();
    fan.elapse(999);
    assert_eq!(fan.read_legacy("poweroff_time"), Ok(Value::Int(i32::MAX)));
    fan.write_legacy("poweroff_time", Value::Int(1)).unwrap();
    fan.elapse(1);
    fan.elapse(998);
    assert_eq!(fan.read_legacy("poweroff_time"), Ok(Value::Int(1)));
    assert_ne!(fan.demand(), Demand::Off);
    fan.elapse(1);
    assert_eq!(fan.demand(), Demand::Off);
}
