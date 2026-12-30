//! Elite uses four touch channels. The other panels use physical keys.
use crate::harness::unit::{MiioLink, Unit};

pub fn a_power_key_held_at_boot_and_a_bounce_have_no_effect() {
    let mut u = Unit::startup();
    u.press_mask(1);
    u.run(5000);
    u.press_mask(0);
    u.run(500);
    assert_eq!(u.get(2, 1), "false");
    assert_eq!(u.transfer().fan.borrow().run_episodes, 0);
    // Below 21 ms on Elite, 30 ms on the 4 family and 50 ms on Smartmi.
    for down in [true, false, true, false] {
        u.press_mask(u8::from(down));
        u.run(1);
    }
    u.run(500);
    assert_eq!(u.get(2, 1), "false", "bounce toggled power");
    assert_eq!(u.transfer().fan.borrow().run_episodes, 0);
    u.press_mask(1);
    u.run(200);
    u.press_mask(0);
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
    let (hold, setting, before, after) = if u.panel().mode == 1 {
        (2000, ids.power, "true", "false")
    } else {
        (7000, ids.lock, "false", "true")
    };
    u.press_mask(u.panel().mode);
    u.run(hold - 500);
    assert_eq!(u.get(setting.0, setting.1), before, "early action");
    u.run(1000);
    assert_eq!(u.get(setting.0, setting.1), after, "missing hold action");
    u.press_mask(0);
    u.run(1000);
    assert_eq!(
        u.get(setting.0, setting.1),
        after,
        "release reversed the action"
    );
    assert_eq!(u.get(ids.mode.0, ids.mode.1), mode, "release added a tap");
}

fn tap(u: &mut Unit, mask: u8) {
    u.press_and_release(mask, 160);
    u.run(600);
}

pub fn mode_taps_visit_every_supported_preset_once() {
    let mut u = Unit::new(Default::default());
    u.on();
    let panel = u.panel();
    let (s, p) = u.ids().mode;
    u.change(s, p, "0");
    tap(&mut u, panel.mode);
    assert_eq!(u.get(s, p), "1");
    if let Some((service, property)) = panel.manual {
        for level in ["1", "2", "3"] {
            tap(&mut u, panel.mode);
            assert_eq!(u.get(s, p), "3");
            assert_eq!(u.get(service, property), level);
        }
    }
    for mode in ["2", "0", "1"] {
        tap(&mut u, panel.mode);
        assert_eq!(u.get(s, p), mode);
        assert!(u.clock() > 0);
    }
}

pub fn rear_taps_cycle_brightness_and_save_the_last_choice() {
    let mut u = Unit::running();
    let (s, p) = u.ids().light;
    let panel = u.panel();
    let [bright, dim, off] = panel.brightness;
    u.change(s, p, bright);
    for expected in [dim, off, bright, dim] {
        tap(&mut u, panel.rear);
        assert_eq!(u.get(s, p), expected);
        assert!(u.clock() > 0);
    }
    u.run(2000);
    u.transfer().pin_reset();
    u.run(6000);
    assert_eq!(u.get(s, p), dim, "the last local tap was not saved");
}

pub fn child_lock_rejects_taps_until_it_is_cleared() {
    let mut u = Unit::running();
    let panel = u.panel();
    let ids = u.ids();
    let light = u.get(ids.light.0, ids.light.1);
    let read = |u: &mut Unit, key: (u32, u32)| u.get(key.0, key.1);
    u.change(ids.lock.0, ids.lock.1, "true");
    for key in [1, panel.mode, panel.rear] {
        tap(&mut u, key);
        assert_eq!(read(&mut u, ids.mode), "2");
        assert_eq!(read(&mut u, ids.light), light);
        assert_eq!(read(&mut u, ids.power), "true");
        assert_eq!(read(&mut u, ids.lock), "true");
        assert!(u.clock() > 0);
    }
    u.change(ids.lock.0, ids.lock.1, "false");
    tap(&mut u, panel.mode);
    assert_eq!(read(&mut u, ids.mode), "0");
}

/// A staggered chord is long enough only when measured from the first
/// key. The MCU must not commission or perform either key's single action.
pub fn the_pair_timer_starts_at_the_second_press() {
    let mut u = Unit::new(Default::default());
    u.on();
    let panel = u.panel();
    u.press_mask(panel.mode);
    u.run(900);
    u.press_and_release(panel.pair, panel.pair_ms - 450);
    u.run(700);
    let ids = u.ids();
    assert_eq!(u.get(ids.power.0, ids.power.1), "true");
    assert_eq!(u.get(ids.mode.0, ids.mode.1), "0");
    assert!(u.host().events_since(91, 1, 0).is_empty());
    assert!(u.host().lines_since("restore", 0).is_empty());
}

pub fn a_locked_pair_respects_the_panel_unlock_policy() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.ids().lock;
    u.change(s, p, "true");
    u.hold_pair(u.panel().pair_ms + 500);
    let remains_locked = u.id == "meb1";
    assert_eq!(u.get(s, p), remains_locked.to_string());
    assert_eq!(
        u.host().events_since(91, 1, 0).len(),
        usize::from(!remains_locked)
    );
    assert!(u.host().lines_since("restore", 0).is_empty());
}

pub fn an_off_panel_skips_the_rear_tap() {
    let mut u = Unit::new(Default::default());
    let panel = u.panel();
    let ids = u.ids();
    u.change(ids.power.0, ids.power.1, "false");
    let light = u.get(ids.light.0, ids.light.1);
    tap(&mut u, panel.rear);
    assert_eq!(u.get(ids.light.0, ids.light.1), light);
    assert_eq!(u.get(ids.power.0, ids.power.1), "false");
    assert_eq!(u.clock(), 0);
    u.on();
    tap(&mut u, panel.rear);
    assert_ne!(u.get(ids.light.0, ids.light.1), light);
}

/// Keeping one key down after the other is released cannot finish the
/// pair, fire a long action or turn its later release into a tap.
pub fn the_pair_is_cancelled_when_a_member_is_released_early() {
    let mut u = Unit::new(Default::default());
    u.on();
    let panel = u.panel();
    u.press_mask(panel.pair);
    u.run(500);
    u.press_and_release(panel.mode, panel.pair_ms.max(7000) + 600);
    u.run(1000);
    let ids = u.ids();
    assert_eq!(u.get(ids.lock.0, ids.lock.1), "false");
    assert_eq!(u.get(ids.power.0, ids.power.1), "true");
    assert_eq!(u.get(ids.mode.0, ids.mode.1), "0");
    assert!(u.host().events_since(91, 1, 0).is_empty());
    assert!(u.host().lines_since("restore", 0).is_empty());
    tap(&mut u, panel.mode);
    assert_eq!(u.get(ids.mode.0, ids.mode.1), "1");
}
