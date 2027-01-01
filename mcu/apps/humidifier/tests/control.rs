//! Decision boundaries for the simulated CA4 water and climate inputs.
use humidifier::products::ca4::PRODUCT as CA4;
use humidifier::{Decision, Demand, FanLevel, Humidifier, Observations};
use smartmi_link::{Properties, Value};

#[test]
fn automatic_demand_follows_the_latest_valid_snapshot() {
    let mut unit = Humidifier::new(&CA4);
    let mut sample = Observations {
        water_level: Some(1),
        fault_code: Some(0),
        ..Observations::default()
    };
    unit.write_numeric(2, 1, Value::Bool(true)).unwrap();
    assert_eq!(unit.decision(), Decision::Unavailable);
    for target in 30..=80 {
        unit.write_numeric(2, 6, Value::Int(target)).unwrap();
        for rh in [target - 1, target, target + 1, 101] {
            sample.relative_humidity_percent = Some(rh as u8);
            unit.observe(sample);
            let expected = if rh > 100 {
                Decision::Unavailable
            } else if rh >= target {
                Decision::AtTarget
            } else {
                Decision::Requested(Demand::Automatic {
                    target_percent: target as u8,
                })
            };
            assert_eq!(unit.decision(), expected);
        }
    }
}

#[test]
fn water_and_fault_take_priority_at_every_manual_level() {
    for level in [FanLevel::One, FanLevel::Two, FanLevel::Three] {
        let mut unit = Humidifier::new(&CA4);
        unit.write_numeric(2, 5, Value::Int(level as i32)).unwrap();
        unit.write_numeric(2, 1, Value::Bool(true)).unwrap();
        for (water, fault, expected) in [
            (
                Some(128),
                Some(0),
                Decision::Requested(Demand::Manual(level)),
            ),
            (Some(129), Some(0), Decision::Unavailable),
            (None, Some(0), Decision::Unavailable),
            (Some(0), Some(0), Decision::Empty),
            (Some(0), Some(15), Decision::Fault(15)),
            (Some(1), Some(16), Decision::Unavailable),
            (Some(1), None, Decision::Unavailable),
        ] {
            unit.observe(Observations {
                water_level: water,
                fault_code: fault,
                ..Observations::default()
            });
            assert_eq!(unit.decision(), expected);
        }
        unit.write_numeric(2, 1, Value::Bool(false)).unwrap();
        assert_eq!(unit.decision(), Decision::Off);
    }
}
