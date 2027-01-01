//! The legacy stop signal is sampled even if the input has not changed.
use fan::products::{za3::PRODUCT as ZA3, za4::PRODUCT as ZA4, za5::PRODUCT as ZA5};
use fan::{Demand, Fan, PanelAction};
use smartmi_link::{Properties, Value};

#[test]
fn releasing_stop_under_lock_prevents_a_delayed_stop_on_unlock() {
    for profile in [&ZA3, &ZA4] {
        let mut fan = Fan::new(profile);
        fan.write_legacy("power", Value::Text("on")).unwrap();
        fan.write_legacy("speed_level", Value::Int(42)).unwrap();
        let running = fan.demand();
        assert_ne!(running, Demand::Off);

        fan.write_legacy("child_lock", Value::Text("on")).unwrap();
        assert_eq!(fan.sample_held_stop(true), None);
        assert_eq!(fan.sample_held_stop(false), None);
        fan.write_legacy("child_lock", Value::Text("off")).unwrap();
        assert_eq!(fan.sample_held_stop(false), None);
        assert_eq!(fan.demand(), running);
    }
}

#[test]
fn an_asserted_legacy_stop_is_effective_immediately_after_unlock() {
    for profile in [&ZA3, &ZA4] {
        let mut fan = Fan::new(profile);
        fan.write_legacy("power", Value::Text("on")).unwrap();
        fan.write_legacy("child_lock", Value::Text("on")).unwrap();
        assert_eq!(fan.sample_held_stop(true), None);
        assert_ne!(fan.demand(), Demand::Off);

        fan.write_legacy("child_lock", Value::Text("off")).unwrap();
        assert_eq!(fan.sample_held_stop(true), Some(0));
        assert_eq!(fan.demand(), Demand::Off);
        assert_eq!(fan.sample_held_stop(true), None);
        assert_eq!(fan.sample_held_stop(false), None);
        assert_eq!(fan.demand(), Demand::Off);
    }
}

#[test]
fn za5_ignores_the_legacy_level_and_still_accepts_its_own_stop() {
    let mut fan = Fan::new(&ZA5);
    fan.write_numeric(2, 1, Value::Bool(true)).unwrap();
    fan.write_numeric(3, 1, Value::Bool(true)).unwrap();
    assert_eq!(fan.sample_held_stop(true), None);
    assert_ne!(fan.demand(), Demand::Off);
    assert!(fan.panel(PanelAction::Stop).is_some());
    assert_eq!(fan.demand(), Demand::Off);
}
