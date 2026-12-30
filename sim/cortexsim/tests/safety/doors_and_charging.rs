//! The doors of the unit, and what charges the air: ionizer, plasma and UV.

use crate::harness::{
    image::{transfer_with_manual_particles, transfer_with_tag},
    sim::{MiioLink, TransferSim},
};

/// Ionizer, plasma and UV go off within a millisecond of an opening door.
pub fn stops_charging_at_an_open_door() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_manual_particles(id);
    let pins = crate::harness::profile::expected(id).air_treatment_pins;
    assert!(!pins.is_empty());
    let on = |s: &TransferSim| pins.iter().filter(|p| s.level(**p)).count();
    s.establish();
    // At different moments of the main loop, which would be too late in most of them.
    for shift in 0..8 {
        s.set(2, 1, "true");
        s.run(2000 + shift);
        assert_eq!(on(&s), pins.len(), "outputs of a running unit");
        s.b.set_guard(true);
        s.run(1);
        assert_eq!(on(&s), 0, "outputs behind an open door");
        s.b.set_guard(false);
        s.run(1000);
    }
}

pub fn stays_off_after_an_open_door() {
    let id = crate::harness::image::reference_board_id();
    let rail = if id == "vb4" { (1, 5) } else { (2, 3) };
    let mut s = transfer_with_tag(id, |_| {});
    let level = |s: &TransferSim| s.level(rail);
    s.establish();
    for (lid, event) in [(false, 3), (true, 4)] {
        let set = |s: &mut TransferSim, open| {
            if lid {
                s.b.set_lid(open)
            } else {
                s.b.set_guard(open)
            }
        };
        s.set(2, 1, "true");
        s.run(3000);
        s.motor(true);
        assert!(level(&s));
        set(&mut s, true);
        s.run(20);
        s.motor(false);
        s.wait_event(9, event, 2000, 0).unwrap();
        s.property(2, 1, "false");
        assert_eq!(level(&s), !lid, "motor output");
        // Refused while open.
        assert_eq!(s.set(2, 1, "true"), 1);
        s.run(500);
        s.motor(false);
        set(&mut s, false);
        s.run(5000);
        s.motor(false);
        s.property(2, 1, "false");
    }
    assert_eq!(s.b.host.events_since(9, 3, 0).len(), 1);
    assert_eq!(s.b.host.events_since(9, 4, 0).len(), 1);
}

/// The Elite's plasma stays off in Sleep until it is switched on there. The steps, the
/// output and the two bytes in the memory are those of the original.
pub fn keeps_its_plasma_out_of_sleep() {
    let id = crate::harness::image::reference_board_id();
    for steps in [
        &[
            ("2 4 1", false, 1, 1),
            ("2 6 false", false, 1, 1),
            ("2 4 2", true, 1, 1),
            ("2 4 3", true, 1, 1),
            ("2 4 1", false, 1, 1),
        ][..],
        &[
            ("2 4 1", false, 1, 1),
            ("2 6 true", true, 1, 0),
            ("2 4 0", true, 1, 0),
            ("2 4 1", true, 1, 0),
            ("2 6 false", false, 1, 1),
            ("2 4 0", true, 1, 1),
        ],
        &[
            ("2 6 false", false, 0, 1),
            ("2 4 1", false, 0, 1),
            ("2 6 true", true, 1, 0),
            ("2 4 0", true, 1, 0),
            ("2 6 false", false, 0, 1),
            ("2 6 true", true, 1, 1),
            ("2 4 1", false, 1, 1),
        ],
    ] {
        let mut s = transfer_with_tag(id, |_| {});
        s.b.ee.borrow_mut().poke(0x81, 1);
        s.b.ee.borrow_mut().poke(0x160, 1);
        s.establish();
        s.set(2, 1, "true");
        s.run(4000);
        for (i, (write, on, plain, asleep)) in steps.iter().enumerate() {
            s.ask(&format!("down set_properties {write}"));
            s.run(500);
            let (plasma, uv) = (s.level((2, 11)), s.level((1, 3)));
            assert_eq!((plasma, uv), (*on, true), "step {i}, {write}");
            s.property(2, 6, if *on { "true" } else { "false" });
            assert_eq!(
                (s.saved(0x81), s.saved(0x160)),
                (*plain, *asleep),
                "stored after step {i}, {write}"
            );
        }
    }
}
