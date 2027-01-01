//! Verified settings reads on all OLED products. Give an unreadable
//! controller a real saved ON image so falling back to OFF is observable.
use super::factory_reset::cold_boot;
use crate::harness::unit::{both, MiioLink, Setup, Slot, Transfer, Unit};

fn noisy_start() -> Unit {
    let mut previous = Unit::running();
    let mut u = Unit::silent(Setup {
        noisy_storage: true,
        ..Default::default()
    });
    let ee = both!(u, b => b.ee.clone());
    let saved = both!(previous, b => b.ee.borrow().memory.clone());
    ee.borrow_mut().memory = saved.clone();
    u.run(8000);
    assert_eq!(u.get(91, 3).parse::<u32>().unwrap() & 32, 32);
    assert_eq!(u.get(u.ids().power.0, u.ids().power.1), "false");
    assert_eq!(both!(u, b => b.fan.borrow().run_episodes), 0);
    assert_eq!(ee.borrow().data_writes, 0);
    assert!(ee.borrow().memory == saved, "EEPROM bytes changed");
    u
}

pub fn unstable_reads_cannot_restore_an_unverified_power_request() {
    let mut u = noisy_start();
    let mut restored = cold_boot(&mut u);
    let ids = restored.ids();
    assert_eq!(restored.get(91, 3).parse::<u32>().unwrap() & 32, 0);
    assert_eq!(restored.get(ids.power.0, ids.power.1), "true");
    assert_eq!(restored.get(ids.mode.0, ids.mode.1), "2");
    assert_eq!(restored.get(ids.favorite.0, ids.favorite.1), "9");
    assert!(restored.clock() > 0);
}

pub fn local_controls_and_contact_protection_survive_unreadable_storage() {
    let mut u = noisy_start();
    match &mut u.board {
        Slot(s) => {
            s.b.set_touch(true);
            s.run(3200);
            s.b.set_touch(false);
        }
        Transfer(s) => s.press_and_release(1, 150),
    }
    u.run(4000);
    assert!(u.clock() > 0);
    assert!(u.number(u.ids().temperature).is_some());
    u.door(true);
    u.run(20);
    assert_eq!(u.clock(), 0);
    u.run(1000);
    assert_eq!(u.get(u.ids().power.0, u.ids().power.1), "false");
    assert_eq!(both!(u, b => b.ee.borrow().data_writes), 0);
    assert_eq!(u.resets(), 0);
}

/// An unchanged request is neither a reason to rewrite an already verified
/// field nor permission to normalize unrelated EEPROM bytes.
pub fn repeated_confirmed_settings_do_not_rewrite_the_eeprom() {
    let mut unit = Unit::new(Default::default());
    let keys = unit.ids();
    let writes = [
        (keys.sound, "false"),
        (keys.favorite, "6"),
        (keys.lock, "true"),
    ];
    for ((s, p), value) in writes {
        unit.change(s, p, value);
    }
    unit.run(3000);
    assert!(unit.transfer().ee.borrow().data_writes > 0);
    let mut restored = cold_boot(&mut unit);
    let ee = restored.transfer().ee.clone();
    let saved = ee.borrow().memory.clone();
    for ((s, p), value) in writes {
        // Smartmi has no child-lock slot. Its one-shot handoff bytes
        // must never be treated as persistent lock storage.
        let volatile = restored.id == "za1" && (s, p) == keys.lock;
        assert_eq!(restored.get(s, p), if volatile { "false" } else { value });
        restored.change(s, p, value);
        assert_eq!(restored.get(s, p), value);
    }
    restored.run(3000);
    assert_eq!(ee.borrow().data_writes, 0);
    assert!(ee.borrow().memory == saved, "EEPROM bytes changed");
    assert_eq!(restored.clock(), 0);
}
