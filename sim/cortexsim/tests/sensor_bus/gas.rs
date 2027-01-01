//! A synthetic SGP30 on the climate bus. An optional part on Elite
//! exercises the firmware path without claiming that the part is fitted.
use crate::harness::{
    gas::Gas,
    miio::{reported_properties, MiioLink},
    unit::Unit,
};
use std::{cell::RefCell, rc::Rc};

fn target(unit: &mut Unit) -> i32 {
    unit.get(91, 30)
        .trim_matches('"')
        .split(',')
        .nth(14)
        .unwrap()
        .parse()
        .unwrap()
}

fn setup(features: u16) -> (Unit, Rc<RefCell<Gas>>) {
    let mut unit = Unit::silent(Default::default());
    {
        let mut particles = unit.transfer().pms.borrow_mut();
        particles.pm25 = 0;
        particles.words[0] = 0;
    }
    let gas = Gas::attach(&mut unit, features);
    unit.run(3500);
    assert_eq!(unit.get(91, 1), "1");
    unit.on();
    (unit, gas)
}

pub fn native_tvoc_distinguishes_warmup_zero_and_a_failed_read() {
    let (mut unit, gas) = setup(0x0022);
    let [minimum, _, _, _, _, maximum] = unit.anchors().1;
    assert!(!gas.borrow().iaq_ms.is_empty());
    assert_eq!(
        unit.get(91, 16),
        "-4004",
        "initialization zero was published"
    );
    assert_eq!(target(&mut unit), minimum);
    unit.run(10_000);
    assert_eq!(unit.get(91, 16), "0", "valid zero went missing");
    assert_eq!(unit.get(91, 17), "-4004", "estimate duplicated native data");
    assert_eq!(unit.set(91, 16, "500"), -4002);
    gas.borrow_mut().ppb = 2000;
    unit.run(2500);
    assert_eq!(unit.get(91, 16), "2000");
    assert_eq!(target(&mut unit), maximum);
    let before = unit.clock();
    unit.run(2000);
    assert!(unit.clock() > before);
    gas.borrow_mut().corrupt = true;
    let raw = gas.borrow().device.measurements;
    unit.run(5500);
    assert_eq!(unit.get(91, 16), "-4004", "bad CRC kept a high ppb sample");
    assert!(gas.borrow().device.measurements > raw);
    assert_eq!(target(&mut unit), minimum);
    gas.borrow_mut().corrupt = false;
    gas.borrow_mut().ppb = 750;
    unit.run(2500);
    assert_eq!(unit.get(91, 16), "750");
    assert_eq!(target(&mut unit), unit.anchors().1[2]);
    assert!(reported_properties(&unit.host().lines)
        .iter()
        .all(|((siid, piid), _)| *siid != 91 || !matches!(piid, 16 | 17)));
    let g = gas.borrow();
    assert!(g.iaq_ms.len() >= 25);
    for pair in g.iaq_ms.windows(2) {
        let gap = pair[1] - pair[0];
        assert!((950..=1050).contains(&gap), "IAQ cadence {gap} ms");
    }
    assert_eq!(g.device.unknown_commands, 0);
    assert_eq!(g.device.crc_errors, 0);
    assert!(g.device.compensations > 0);
    assert_eq!(unit.resets(), 0);
}

pub fn raw_only_sensor_uses_the_index_without_claiming_native_ppb() {
    let (mut unit, gas) = setup(0x0010);
    let [minimum, _, _, _, _, maximum] = unit.anchors().1;
    assert_eq!(target(&mut unit), minimum);
    gas.borrow_mut().device.raw[0].ethanol = 10_000;
    unit.run(45_000);
    assert_eq!(unit.get(91, 16), "-4004");
    assert_eq!(unit.get(91, 17), "2000", "the index equivalent saturates");
    assert_eq!(unit.set(91, 17, "500"), -4002);
    assert!(gas.borrow().iaq_ms.is_empty());
    assert!(gas.borrow().device.measurements > 40);
    assert_eq!(target(&mut unit), maximum);
    let climate = unit.ids().humidity;
    assert!(unit.number(climate).is_some());
    if unit.id == "za1" {
        assert!(unit.number((3, 1)).is_some_and(|v| v >= 400.));
    }
    gas.borrow_mut().device.silent = true;
    unit.run(6000);
    assert_eq!(unit.get(91, 17), "-4004");
    assert_eq!(target(&mut unit), minimum);
    assert_eq!(unit.resets(), 0);
}

/// A device at the optional address is not proof of an SGP30.
pub fn unrecognized_sensor_is_never_started_or_repeatedly_probed() {
    let (mut unit, gas) = setup(0x1020);
    unit.run(5000);
    assert_eq!(unit.get(91, 16), "-4004");
    assert_eq!(unit.get(91, 17), "-4004");
    assert!(unit.number(unit.ids().humidity).is_some());
    let g = gas.borrow();
    assert_eq!(g.feature_reads, 1);
    assert!(!g.device.started());
    assert_eq!(g.device.measurements, 0);
    assert!(g.iaq_ms.is_empty());
    assert_eq!(unit.resets(), 0);
}

pub fn resumes_gas_measurements_after_a_silent_start() {
    let mut u = Unit::startup();
    let gas = u.transfer().gas.as_ref().unwrap().clone();
    gas.borrow_mut().silent = true;
    u.run(4000);
    assert_eq!(gas.borrow().measurements, 0);
    gas.borrow_mut().silent = false;
    u.on();
    // Humidity compensation is sent on the sixth good measurement.
    u.run(3000);
    assert!(
        gas.borrow().measurements > 0,
        "gas identification did not resume"
    );
    assert!(gas.borrow().compensations > 0, "no humidity compensation");
    assert!(u.number((3, 1)).is_some());
    gas.borrow_mut().power_cut();
    let before = gas.borrow().measurements;
    u.run(5000);
    assert!(
        gas.borrow().measurements > before,
        "measurement did not recover"
    );
    assert_eq!(u.resets(), 0);
}
