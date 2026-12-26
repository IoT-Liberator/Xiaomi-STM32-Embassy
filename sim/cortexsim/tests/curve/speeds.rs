//! The speeds of Favorite and Auto.

use crate::harness::{image::transfer_with_tag, sim::{Machine, MiioLink, Sim}};

/// An EEPROM word that is no favorite speed stays as it is until a favorite is
/// chosen.
pub fn keeps_an_unknown_favorite_word() {
    let id = crate::harness::image::board_id();
    for word in [u32::MAX, 199, 70_000] {
        let bytes = word.to_le_bytes();
        let blank = {
            let s = transfer_with_tag(id, |_| {});
            let ee = s.b.ee.borrow();
            let mut image: Vec<u8> = (0..0x800).map(|i| ee.peek(i)).collect();
            image[0x74..0x78].copy_from_slice(&bytes);
            image
        };
        let before = blank.clone();
        let mut s = transfer_with_tag(id, |o| o.eeprom = Some(blank));
        s.establish();
        s.set(8, 1, "true");
        s.run(1500);
        let changed: Vec<usize> = (0..0x800).filter(|&i| s.saved(i) != before[i]).collect();
        assert!(!changed.is_empty() && changed.iter().all(|i| (0x54..0x58).contains(i)), "{word}: {changed:x?}");
        s.set(9, 5, "3");
        s.run(1500);
        let saved = u32::from_le_bytes(std::array::from_fn(|i| s.saved(0x74 + i)));
        assert_eq!(saved, if id == "vb4" { 900 } else { 1050 });
    }
}

/// 9:2 is the speed of Favorite, 9:5 its level or 12, 2:5 the band of the
/// requested speed, 9:9 the manual level.
pub fn runs_at_a_favorite_speed() {
    let id = crate::harness::image::board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    let vb4 = id == "vb4";
    let (low, medium, level4, top) = if vb4 { (860, 1050, 1050, 1650) } else { (900, 1250, 1250, 2000) };
    s.ask("down set_properties 2 1 true 2 4 2 9 5 4");
    s.run(1500);
    s.property(9, 2, &level4.to_string());
    for (rpm, level, band) in [(low, "2", "1"), (low + 1, "12", "2"), (medium, "4", "2"), (medium + 1, "12", "3"), (1111, "12", if vb4 { "3" } else { "2" })] {
        s.set(9, 2, &rpm.to_string());
        s.run(700);
        s.property(9, 2, &rpm.to_string());
        s.property(9, 5, level);
        s.property(2, 5, band);
        s.property(9, 4, &rpm.to_string());
        s.property(2, 4, "2");
    }
    // It is saved, and other modes leave it alone.
    let saved = u32::from_le_bytes(std::array::from_fn(|i| s.saved(0x74 + i)));
    assert_eq!(saved, 1111);
    s.set(9, 9, "1");
    s.run(700);
    for (siid, piid, value) in [(2, 4, "3"), (2, 5, "1"), (9, 9, "1"), (9, 2, "1111")] {
        s.property(siid, piid, value);
    }
    s.ask("down set_properties 2 4 2");
    s.run(700);
    s.set(2, 5, "2");
    s.run(700);
    s.property(2, 4, "3");
    s.property(9, 9, "2");
    // The motor keeps to its own range.
    s.set(2, 4, "2");
    s.set(9, 2, "2300");
    s.run(700);
    s.property(9, 2, "2300");
    s.property(9, 4, &top.to_string());
    for bad in ["199", "2301", "-5", "70000", "true"] {
        assert!(s.ask(&format!("down set_properties 9 2 {bad}")).ends_with("9 2 -4005"), "{bad}");
    }
    // The band stays when the unit goes off.
    s.set(2, 1, "false");
    s.run(700);
    s.property(2, 5, "3");
    s.property(9, 2, "2300");
}

/// Auto runs the speeds of the original for each reading, on the way up and down:
/// PM2.5, then the clock of the fan in Hz.
pub fn auto_steps_are_those_of_the_original() {
    let id = crate::harness::image::board_id();
    let mut s = transfer_with_tag(id, |_| {});
    // How long the original can take, with the ramp of the motor.
    let (steps, limit): (&[(u16, u32)], u64) = match id {
        "meb1" => (&[(20, 118), (21, 225), (35, 225), (36, 288), (55, 288), (56, 313), (100, 313), (101, 350), (150, 350), (151, 425), (150, 350), (100, 313), (55, 288), (35, 225), (20, 118)], 8000),
        "vb4" => (&[(20, 122), (21, 215), (35, 215), (36, 225), (55, 225), (56, 262), (100, 262), (101, 340), (149, 340), (150, 412), (149, 340), (100, 262), (55, 225), (35, 215), (20, 122)], 4000),
        "za1" => (&[(20, 105), (21, 160), (35, 160), (36, 312), (40, 312), (41, 352), (55, 352), (56, 425), (150, 425), (151, 538), (150, 425), (55, 352), (40, 312), (35, 160), (20, 105)], 4000),
        // Within 7 of a limit a change ends one step early. From 17 to 20 see below.
        _ => (&[(18, 112), (35, 112), (36, 225), (17, 225), (20, 225), (16, 112), (43, 262), (55, 262), (63, 312), (17, 312), (16, 112), (63, 312), (35, 262), (16, 112), (101, 312), (108, 375), (56, 375), (55, 312), (158, 500), (101, 500), (100, 375), (143, 375)], 12_500),
    };
    s.b.set_pm25(steps[0].0);
    s.establish();
    s.set(2, 1, "true");
    let samples = steps.iter().map(|&(pm, hz)| {
        // At 17 the original 4 keeps the previous speed. The firmware
        // selects the second step even after a drop from a higher one.
        let expected = if id == "mb5" && pm == 17 { 225 } else { hz };
        (pm, hz, expected)
    });
    if let Err(failure) = verify_auto(&mut s, samples, limit) {
        panic!("{id} {failure}");
    }
}

/// Apply each sample for the original settling time. The expected clock
/// can deliberately differ from the original's at a hysteresis boundary.
pub fn verify_auto<B: Machine>(
    sim: &mut Sim<B>,
    samples: impl IntoIterator<Item = (u16, u32, u32)>,
    settle_ms: u64,
) -> Result<(), String> {
    for (pm, original, expected) in samples {
        sim.b.set_pm25(pm);
        sim.run(settle_ms);
        let clock = sim.clock();
        if clock == 0 || clock.abs_diff(expected) > 1 {
            return Err(format!("at {pm}: {clock} Hz, wanted {expected}, the original {original}"));
        }
    }
    Ok(())
}
