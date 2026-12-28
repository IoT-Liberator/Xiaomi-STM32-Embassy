//! A new machine inherits only the EEPROM. Verify the precondition on a
//! cold boot too, so a failed settings writer cannot pass by loading defaults.
use crate::harness::unit::{MiioLink, Unit, both};

pub(super) fn cold_boot(source: &mut Unit) -> Unit {
    let saved = both!(source, b => b.ee.borrow().memory.clone());
    let mut next = Unit::silent(Default::default());
    both!(next, b => b.ee.borrow_mut().memory = saved);
    next.run(8000);
    next
}

#[test]
fn the_two_key_reset_survives_power_loss_after_the_write() {
    let mut unit = Unit::running();
    let ids = unit.ids();
    assert!(unit.keeps(ids.sound, "false"));
    unit.run(3000);
    let mut saved = cold_boot(&mut unit);
    let (power, mode, sound) = (ids.power, ids.mode, ids.sound);
    assert_eq!(saved.get(power.0, power.1), "true");
    assert_eq!(saved.get(mode.0, mode.1), "2");
    assert_eq!(saved.get(sound.0, sound.1), "false");
    assert!(saved.clock() > 0);

    let lines = saved.hold_pair(15_500);
    assert!(lines.iter().any(|line| line == "restore"));
    saved.run(3000);
    let mut restored = cold_boot(&mut saved);
    let stays_on = unit.id == "meb1";
    for u in [&mut saved, &mut restored] {
        assert_eq!(
            u.get(power.0, power.1),
            if stays_on { "true" } else { "false" }
        );
        assert_eq!(u.get(mode.0, mode.1), "0");
        assert_eq!(u.get(sound.0, sound.1), "true");
        assert_eq!(u.clock() > 0, stays_on);
        assert_eq!(u.resets(), 0);
    }
    if !stays_on {
        assert_eq!(both!(restored, b => b.fan.borrow().run_episodes), 0);
    }
}
