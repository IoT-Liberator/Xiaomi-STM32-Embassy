//! The speeds of Favorite and Auto.

use crate::harness::{
    image::transfer_with_tag,
    sim::MiioLink,
    unit::{both, Unit},
};

/// An EEPROM word that is no favorite speed stays as it is until a favorite is
/// chosen.
pub fn keeps_an_unknown_favorite_word() {
    let id = crate::harness::image::reference_board_id();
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
        assert!(
            !changed.is_empty() && changed.iter().all(|i| (0x54..0x58).contains(i)),
            "{word}: {changed:x?}"
        );
        s.set(9, 5, "3");
        s.run(1500);
        let saved = u32::from_le_bytes(std::array::from_fn(|i| s.saved(0x74 + i)));
        assert_eq!(saved, if id == "vb4" { 900 } else { 1050 });
    }
}

/// 9:2 is the speed of Favorite, 9:5 its level or 12, 2:5 the band of the
/// requested speed, 9:9 the manual level.
pub fn runs_at_a_favorite_speed() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    let vb4 = id == "vb4";
    let (low, medium, level4, top) = if vb4 {
        (860, 1050, 1050, 1650)
    } else {
        (900, 1250, 1250, 2000)
    };
    s.ask("down set_properties 2 1 true 2 4 2 9 5 4");
    s.run(1500);
    s.property(9, 2, &level4.to_string());
    for (rpm, level, band) in [
        (low, "2", "1"),
        (low + 1, "12", "2"),
        (medium, "4", "2"),
        (medium + 1, "12", "3"),
        (1111, "12", if vb4 { "3" } else { "2" }),
    ] {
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
        assert!(
            s.ask(&format!("down set_properties 9 2 {bad}"))
                .ends_with("9 2 -4005"),
            "{bad}"
        );
    }
    // The band stays when the unit goes off.
    s.set(2, 1, "false");
    s.run(700);
    s.property(2, 5, "3");
    s.property(9, 2, "2300");
}

/// With no host parameters, Auto uses a fresh sample at boot and then the minute mean.
pub fn auto_uses_fresh_samples_then_the_minute_mean() {
    let mut unit = Unit::silent(Default::default());
    let (_, speeds) = unit.anchors();
    both!(unit, board => {
        let mut particles = board.pms.borrow_mut();
        particles.pm25 = 20;
        particles.words[0] = 0;
    });
    unit.run(3500);
    unit.on();
    let curve = |unit: &mut Unit| {
        unit.get(91, 30)
            .trim_matches('"')
            .split(',')
            .map(|field| field.parse::<i32>().ok())
            .collect::<Vec<_>>()
    };
    let at_boot = curve(&mut unit);
    assert_eq!(
        (at_boot[4], at_boot[5], at_boot[9], at_boot[13], at_boot[14]),
        (Some(1), Some(0), Some(0), None, Some(speeds[1])),
        "{}: the default curve did not use fresh particles before the mean: {at_boot:?}",
        unit.id,
    );

    unit.run(30_000);
    assert_eq!(curve(&mut unit)[13], Some(200));
    both!(unit, board => board.pms.borrow_mut().pm25 = 60);
    unit.run(3000);
    let response = curve(&mut unit);
    assert!((201..600).contains(&response[13].unwrap()), "{response:?}");

    unit.run(80_000);
    let settled = curve(&mut unit);
    assert_eq!(settled[13], Some(600));
    // PM2.5 = 60 is one ninth of the way from 55 to 100.
    let target = speeds[3] + (speeds[4] - speeds[3] + 4) / 9;
    let deadband = (speeds[5] - speeds[0] + 50) / 100;
    let reported = settled[14].unwrap();
    assert!(
        reported.abs_diff(target) <= deadband as u32,
        "{}: wrong default demand at 60: {settled:?}, expected {target}",
        unit.id,
    );
    assert_eq!(settled[15], Some(reported), "the ramp did not finish");
    let scale = crate::harness::profile::RPM_PER_HZ;
    assert!(
        (unit.clock() * scale).abs_diff(reported as u32) <= scale,
        "{}: the default curve did not drive the motor at {reported}",
        unit.id,
    );
}
