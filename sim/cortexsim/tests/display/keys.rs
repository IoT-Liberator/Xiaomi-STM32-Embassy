//! Elite uses four touch channels. The other panels use physical keys.
use crate::harness::unit::{MiioLink, Unit};

fn key(u: &mut Unit, index: usize, down: bool) {
    if u.id == "meb1" {
        u.transfer().set_touch(u8::from(down) << index);
    } else {
        u.transfer().set_key(index, down);
    }
}

pub fn a_power_key_held_at_boot_and_a_bounce_have_no_effect() {
    let mut u = Unit::startup();
    key(&mut u, 0, true);
    u.run(5000);
    key(&mut u, 0, false);
    u.run(500);
    assert_eq!(u.get(2, 1), "false");
    assert_eq!(u.transfer().fan.borrow().run_episodes, 0);
    // Below 21 ms on Elite, 30 ms on the 4 family and 50 ms on Smartmi.
    for down in [true, false, true, false] {
        key(&mut u, 0, down);
        u.run(1);
    }
    u.run(500);
    assert_eq!(u.get(2, 1), "false", "bounce toggled power");
    assert_eq!(u.transfer().fan.borrow().run_episodes, 0);
    key(&mut u, 0, true);
    u.run(200);
    key(&mut u, 0, false);
    u.run(1200);
    assert_eq!(u.get(2, 1), "true", "next press lost");
    assert!(u.clock() > 0);
}

pub fn a_hold_fires_once_and_never_taps_on_release() {
    let mut u = Unit::new(Default::default());
    u.on();
    let ids = u.ids();
    let mode = u.get(ids.mode.0, ids.mode.1);
    // Smartmi holds Power to switch off. The others hold Mode to toggle the lock.
    let (index, hold, setting, before, after) = if u.id == "za1" {
        (0, 2000, ids.power, "true", "false")
    } else {
        (1, 7000, ids.lock, "false", "true")
    };
    key(&mut u, index, true);
    u.run(hold - 500);
    assert_eq!(u.get(setting.0, setting.1), before, "early action");
    u.run(1000);
    assert_eq!(u.get(setting.0, setting.1), after, "missing hold action");
    key(&mut u, index, false);
    u.run(1000);
    assert_eq!(u.get(setting.0, setting.1), after, "release reversed the action");
    assert_eq!(u.get(ids.mode.0, ids.mode.1), mode, "release added a tap");
}
