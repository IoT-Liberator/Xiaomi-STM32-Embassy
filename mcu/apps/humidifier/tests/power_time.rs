//! CA4 2:9 measures time with power requested, independently of the sensors.

use humidifier::products::ca4::PRODUCT as CA4;
use humidifier::{Decision, Humidifier, Observations};
use smartmi_link::{Properties, Value};

fn power(unit: &mut Humidifier, on: bool) {
    unit.write_numeric(2, 1, Value::Bool(on)).unwrap();
}

fn expect_seconds(unit: &Humidifier, seconds: i32) {
    assert_eq!(unit.read_numeric(2, 9), Ok(Value::Int(seconds)));
}

#[test]
fn every_start_phase_keeps_the_same_whole_second_boundaries() {
    for phase in 0..1000 {
        let mut unit = Humidifier::new(&CA4);
        unit.elapse(phase);
        power(&mut unit, true);
        unit.elapse(999 - phase);
        expect_seconds(&unit, 0);
        unit.elapse(1);
        expect_seconds(&unit, 1);
        power(&mut unit, false);
        unit.elapse(12_999);
        expect_seconds(&unit, 1);
        power(&mut unit, true);
        unit.elapse(1);
        expect_seconds(&unit, 2);
    }
}

#[test]
fn measurements_and_rejected_writes_never_replace_the_counter() {
    let mut unit = Humidifier::new(&CA4);
    power(&mut unit, true);
    unit.elapse(70_000_000);
    unit.observe(Observations {
        fault_code: Some(0),
        water_level: Some(0),
        actual_speed_rpm: Some(0),
        auxiliary: Some([123, 456, 789]),
        ..Observations::default()
    });
    assert_eq!(unit.decision(), Decision::Empty);
    unit.elapse(1000);
    assert!(unit.write_numeric(2, 9, Value::Int(0)).is_err());
    expect_seconds(&unit, 70_001);
    assert_eq!(unit.read_numeric(2, 10), Ok(Value::Int(456)));
    assert_eq!(unit.read_numeric(2, 11), Ok(Value::Int(789)));
    unit.observe(Observations::default());
    expect_seconds(&unit, 70_001);
    assert!(unit.read_numeric(2, 10).is_err());
    assert!(unit.read_numeric(2, 11).is_err());
}

#[test]
fn a_late_checkpoint_adds_the_previous_total_only_once() {
    let mut earlier = Humidifier::new(&CA4);
    power(&mut earlier, true);
    earlier.elapse(70_000_000);
    power(&mut earlier, false);

    let mut unit = Humidifier::new(&CA4);
    power(&mut unit, true);
    unit.elapse(3000);
    power(&mut unit, false);
    let touched = unit.numeric_mask(2, 1);
    power(&mut unit, true);
    unit.elapse(1000);
    for _ in 0..2 {
        unit.restore_untouched(&earlier, touched);
        expect_seconds(&unit, 70_004);
    }

    let mut restarted = Humidifier::new(&CA4);
    assert!(restarted.restore_settings(unit.settings()));
    expect_seconds(&restarted, 70_003);
    assert_eq!(restarted.decision(), Decision::Off);
}

#[test]
fn long_delays_cannot_wrap_to_a_negative_time_or_revive_power() {
    let mut unit = Humidifier::new(&CA4);
    power(&mut unit, true);
    unit.elapse(u64::MAX);
    unit.elapse(1000);
    expect_seconds(&unit, i32::MAX);
    power(&mut unit, false);
    assert!(unit.restore_settings(unit.settings()));
    assert_eq!(unit.decision(), Decision::Off);
    expect_seconds(&unit, i32::MAX);
}
