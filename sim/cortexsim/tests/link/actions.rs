//! MIIO actions have a separate address space. A property or event with
//! the same numbers must never be treated as an action, or vice versa.

use crate::harness::unit::{MiioLink, Unit};

fn action(u: &mut Unit, service: u32, action: u32, code: i32) {
    let reply = u.ask(&format!("down action {service} {action}"));
    assert_eq!(reply.trim(), format!("result {service} {action} {code}"));
}

#[test]
fn the_power_action_toggles_only_where_advertised() {
    let mut u = Unit::new(Default::default());
    let (s, p) = u.ids().power;
    u.change(s, p, "false");
    u.run(1500);
    assert_eq!(u.clock(), 0);
    let toggle_service = match u.id {
        "mb3" => 8,
        "za1" => {
            action(&mut u, 2, 1, -4003);
            action(&mut u, 8, 1, -4003);
            u.run(1500);
            assert_eq!(u.get(s, p), "false");
            assert_eq!(u.clock(), 0);
            return;
        }
        _ => 2,
    };
    action(&mut u, toggle_service, 1, 0);
    u.run(1500);
    assert_eq!(u.get(s, p), "true");
    assert!(u.clock() > 0);
    action(&mut u, toggle_service, 1, 0);
    u.run(500);
    assert_eq!(u.get(s, p), "false");
    assert_eq!(u.clock(), 0);
}

#[test]
fn the_mode_action_is_distinct_from_speed_and_lock_events() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.ids().mode;
    u.change(s, p, "0");
    let (service, next) = match u.id {
        "mb3" => (8, 2),
        "za1" => {
            for (service, next) in [(9, 1), (9, 2), (8, 2)] {
                action(&mut u, service, next, -4003);
            }
            assert_eq!(u.get(s, p), "0");
            return;
        }
        _ => (9, 1),
    };
    for mode in ["1", "3", "3", "3", "2", "0"] {
        action(&mut u, service, next, 0);
        assert_eq!(u.get(s, p), mode);
    }
    assert!(u.clock() > 0);
    assert!(u.host().events_since(9, 1, 0).is_empty());
}

pub fn the_manual_level_action_wraps_from_three_to_one() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.panel().manual.expect("manual level property");
    let (mode_s, mode_p) = u.ids().mode;
    u.change(mode_s, mode_p, "3");
    u.change(s, p, "1");
    for level in ["2", "3", "1"] {
        action(&mut u, 9, 2, 0);
        u.run(800);
        assert_eq!(u.get(s, p), level);
        assert_eq!(u.get(mode_s, mode_p), "3");
        assert!(u.clock() > 0);
    }
    assert!(u.host().events_since(9, 2, 0).is_empty());
}

pub fn the_filter_action_respects_tag_ownership_and_the_wire_map() {
    let mut u = Unit::new(Default::default());
    let (s, p) = u.expected().set_filter_hours;
    let (hs, hp) = u.ids().hours;
    let reader = u.transfer().rfid.clone().unwrap();
    let used = || reader.borrow().tag.as_ref().unwrap().word(8);
    u.change(s, p, "17");
    u.run(2000);
    assert_eq!(u.get(hs, hp), "17");
    assert_eq!(used(), 17 * 3600);

    if matches!(u.id, "mb5" | "vb4") {
        action(&mut u, 4, 1, 0);
        u.run(2000);
        assert_eq!(u.get(hs, hp), "0");
        assert_eq!(used(), 0);
        u.door(true);
        u.run(300);
        reader.borrow_mut().tag = None;
        u.door(false);
        u.run(3500);
        action(&mut u, 4, 1, -4004);
        assert_eq!(u.get(hs, hp), "-4004");
    } else {
        action(&mut u, 4, 1, -4003);
        u.run(2000);
        assert_eq!(u.get(hs, hp), "17");
        assert_eq!(used(), 17 * 3600);
    }
}
