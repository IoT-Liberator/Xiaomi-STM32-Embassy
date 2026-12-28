//! A fallback used by the controller is not a setting from the host.
//! Unrelated writes must preserve the erased slots, while an explicit SET
//! must stick even if the requested value equals that fallback.
use crate::factory_reset::cold_boot;
use crate::harness::unit::{MiioLink, Unit};

pub fn a_first_explicit_setting_survives_a_cold_boot() {
    let mut unit = Unit::new(Default::default());
    let ids = unit.ids();
    let (service, field) = ids.favorite;
    let rpm = match unit.id {
        "mb5" => Some("450"),
        "vb4" => Some("490"),
        "meb1" | "za1" => None,
        _ => unreachable!(),
    };
    assert!(unit.keeps(ids.sound, "false"));
    unit.run(3000);
    let mut saved = cold_boot(&mut unit);
    assert_eq!(saved.get(ids.sound.0, ids.sound.1), "false");
    for u in [&mut unit, &mut saved] {
        assert_eq!(
            u.get(service, field),
            if rpm.is_some() { "12" } else { "14" }
        );
        if rpm.is_some() {
            assert_eq!(u.get(9, 2), "-1");
            assert_eq!(u.get(14, 1), "-1");
        }
    }

    saved.change(service, field, "0");
    if rpm.is_some() {
        saved.change(14, 1, "1");
    }
    saved.run(3000);
    let mut restored = cold_boot(&mut saved);
    for u in [&mut saved, &mut restored] {
        assert_eq!(u.get(service, field), "0");
        if let Some(value) = rpm {
            assert_eq!(u.get(9, 2), value);
            assert_eq!(u.get(14, 1), "1");
        }
        assert_eq!(u.clock(), 0);
    }
}
