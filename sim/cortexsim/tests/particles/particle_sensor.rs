//! The particle sensor: its supply, its three kinds, and a sensor that has gone silent.

use crate::harness::{
    image::transfer_with_tag,
    miio::reported_properties,
    unit::{MiioLink, Setup, Unit},
};

pub fn reads_particles_through_the_sensor_line() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    s.run(9000);
    let asleep = s.b.pms.borrow().frames_sent;
    s.run(10_000);
    assert_eq!(
        s.b.pms.borrow().frames_sent,
        asleep,
        "the sensor runs while the unit is off"
    );
    s.set(2, 1, "true");
    s.run(4000);
    assert!(s.b.pms.borrow().frames_sent > asleep + 2);
    s.property(3, 4, "86");
    s.property(2, 2, "0");
    // Silent for good: a fault, but not at once.
    s.b.pms.borrow_mut().enabled = false;
    s.run(4000);
    s.property(2, 2, "0");
    s.run(14_000);
    s.property(2, 2, "1");
    s.b.pms.borrow_mut().enabled = true;
    s.run(2500);
    s.property(2, 2, "0");
}

/// Elite and Smartmi: the particle sensor runs with the unit, and the Elite's motor
/// has its supply before the clock and loses its release at an open door.
pub fn powers_its_sensor_and_motor() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let elite = id == "meb1";
    let sensor = if elite { (0, 0) } else { (0, 15) };
    let (supply, release) = ((3, 2), (2, 0));
    s.establish();
    s.run(3000);
    assert!(!s.level(sensor), "the sensor runs with the unit off");
    s.set(2, 1, "true");
    let (mut supplied, mut clocked) = (None, None);
    for ms in 0..1000 {
        s.run(1);
        if s.level(supply) {
            supplied.get_or_insert(ms);
        }
        if s.clock() > 0 {
            clocked.get_or_insert(ms);
        }
    }
    assert!(s.level(sensor), "the sensor sleeps with the unit on");
    if elite {
        let lead = clocked.unwrap() - supplied.unwrap();
        assert!(
            (270..=350).contains(&lead),
            "supply {lead} ms ahead of the clock"
        );
        assert!(s.level(release));
        s.b.set_guard(true);
        s.run(60);
        assert!(!s.level(release) && s.level(supply));
        assert_eq!(s.clock(), 0);
        s.b.set_guard(false);
        s.run(1000);
        assert!(!s.level(release), "released although the unit is off");
        s.set(2, 1, "true");
        s.run(1000);
        assert!(s.level(release) && s.level(supply));
    }
    s.set(2, 1, "false");
    s.run(500);
    assert_eq!(s.level(sensor), !elite, "only the Smartmi lets it run on");
    assert!(!elite || !s.level(supply));
    s.run(2500);
    assert!(!s.level(sensor));
}

/// Companion fields follow the installed sensor. A module which accepts
/// Wake restores the stream without a GPIO pulse on every OLED board.
pub fn names_its_particle_sensor() {
    let mut u = Unit::silent(Setup::default());
    {
        let b = &mut u.board.b;
        let mut p = b.pms.borrow_mut();
        (p.words[0], p.words[9]) = (37, 0);
    };
    u.run(3500);
    assert_eq!(u.get(91, 1), "1");
    let check = |u: &mut Unit, expected: [(u32, &str); 6], coarse: &str| {
        for (piid, value) in expected {
            assert_eq!(u.get(91, piid), value, "{} 91:{piid}", u.id);
        }
        assert_eq!(u.get(91, 15), coarse, "{} 91:15", u.id);
        // Elite and 4 Pro also expose the index through their stock profile.
        if matches!(u.id, "meb1" | "vb4") {
            assert_eq!(u.get(3, 8), coarse, "{} 3:8", u.id);
        }
    };
    u.on();
    let (siid, piid) = u.ids().pm25;
    let h44 = [
        (14, r#""H44""#),
        (10, "7"),
        (11, "91"),
        (12, "-4004"),
        (13, "-4004"),
        (2, "4071"),
    ];
    check(&mut u, h44, "37");

    {
        let b = &mut u.board.b;
        let mut p = b.pms.borrow_mut();
        (p.header, p.words[0]) = (0x42, 640);
    };
    u.run(5000);
    check(
        &mut u,
        [
            (14, r#""H42""#),
            (10, "7"),
            (11, "91"),
            (12, "640"),
            (13, "-4004"),
            (2, "4079"),
        ],
        "-4004",
    );
    assert_eq!(
        u.get(siid, piid),
        "37",
        "H42 raw PM2.5 of 60 was not converted"
    );

    let mut link = crate::oled::attach(&mut u);
    let mut sample = crate::particle_uart::measurement(0x43, 0x80, 300);
    // An H43 word at the H42/H44 PM10 offset is not a PM10 reading.
    sample[8..10].copy_from_slice(&123u16.to_be_bytes());
    crate::particle_uart::checksum(&mut sample);
    for _ in 0..3 {
        link.send(&sample);
    }
    link.answer(115);
    link.send(&sample);
    check(
        link.board,
        [
            (14, r#""H43""#),
            (10, "-4004"),
            (11, "-4004"),
            (12, "-4004"),
            (13, r#""00000001000200030004""#),
            (2, "4083"),
        ],
        "-4004",
    );
    assert_eq!(
        link.board.get(siid, piid),
        "260",
        "H43 stream or calibration missing"
    );
    link.board.run(3000);
    assert_eq!(
        link.peer.sent(),
        crate::particle_uart::DIALOGUE.concat(),
        "asked again"
    );
    let mut replaced = link.board.board.b.pms.borrow().frame();
    replaced[0] = 0x44;
    replaced[6..8].copy_from_slice(&300u16.to_be_bytes());
    replaced[10..12].copy_from_slice(&8u16.to_be_bytes());
    crate::particle_uart::checksum(&mut replaced);
    for _ in 0..3 {
        link.send(&replaced);
    }
    check(&mut u, h44, "8");
    assert_eq!(
        u.get(siid, piid),
        "300",
        "H43 calibration survived replacement"
    );
    assert_eq!(u.resets(), 0);
}

/// A clean fine reading and one H44 frame are enough for the unitless index
/// to raise Auto. Another sensor kind or silence removes that floor.
pub fn auto_uses_only_the_current_h44_index() {
    let mut u = Unit::silent(Setup::default());
    crate::harness::gas::Gas::steady_if_fitted(&mut u);
    u.board.b.pms.borrow_mut().period_ms = 0;
    u.run(3500);
    u.on();
    let (_, speeds) = u.anchors();
    let target = |u: &mut Unit| -> i32 {
        u.get(91, 30)
            .trim_matches('"')
            .split(',')
            .nth(14)
            .unwrap()
            .parse()
            .unwrap()
    };
    let send = |u: &mut Unit, header, pm10, index, flag| {
        {
            let b = &mut u.board.b;
            let mut p = b.pms.borrow_mut();
            (p.header, p.pm25, p.pm10, p.words[0], p.words[9]) = (header, 20, pm10, index, flag);
        };
        u.send_particle_frame();
        u.run(500);
    };

    // The direct index is 80. The low PM2.5 and third word cannot reach the top band.
    send(&mut u, 0x44, 30, 80, 0);
    assert_eq!(
        target(&mut u),
        speeds[5],
        "the first H44 did not raise Auto"
    );
    assert_eq!(u.get(91, 15), "80");
    let (siid, piid) = u.ids().pm25;
    assert_eq!(u.get(siid, piid), "20");

    // The low flag nibble is 1. The index is (70 - 20) * 13 / 20 = 32,
    // which reaches band 3 despite the unchanged direct word.
    send(&mut u, 0x44, 70, 80, 0xa1);
    assert_eq!(
        target(&mut u),
        speeds[3],
        "Auto did not use the flagged index"
    );
    assert_eq!(u.get(91, 15), "32");
    assert_eq!(u.set(91, 15, "100"), -4002, "the index accepts writes");
    assert_eq!(u.get(91, 15), "32");

    send(&mut u, 0x42, 200, 80, 0);
    assert_eq!(
        u.get(91, 11),
        "200",
        "the H42 frame did not replace H44 data"
    );
    assert!(
        target(&mut u) <= speeds[1],
        "the old coarse floor survived replacement"
    );
    assert_eq!(u.get(91, 15), "-4004", "the old index survived replacement");

    send(&mut u, 0x44, 30, 80, 0);
    assert_eq!(target(&mut u), speeds[5], "H44 did not restore the floor");
    assert_eq!(u.get(91, 15), "80");
    u.run(2500);
    assert_eq!(u.get(91, 15), "80", "the index expired early");
    assert_eq!(u.get(siid, piid), "20", "PM2.5 expired early");
    u.run(3500);
    assert_eq!(u.get(siid, piid), "-4004", "PM2.5 survived expiry");
    assert_eq!(
        target(&mut u),
        speeds[0],
        "the coarse floor survived expiry"
    );
    assert_eq!(u.get(91, 15), "-4004", "the index survived expiry");

    send(&mut u, 0x44, 30, 80, 0);
    assert_eq!(
        target(&mut u),
        speeds[5],
        "the floor did not recover after silence"
    );
    assert_eq!(u.get(91, 15), "80");
    assert_eq!(
        u.get(siid, piid),
        "20",
        "PM2.5 did not recover after silence"
    );
    assert!(
        reported_properties(&u.host().lines)
            .iter()
            .all(|(id, _)| *id != (91, 15)),
        "announced the GET-only index"
    );
    assert_eq!(u.resets(), 0);
}

/// A dark display lets the sensor sleep: it may not hide a dead one.
pub fn notices_a_dead_sensor_in_the_dark() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.b.pms.borrow_mut().pm25 = 200;
    s.establish();
    s.set(2, 1, "true");
    s.run(8000);
    s.set(13, 2, "0");
    s.run(5000);
    let fast: u32 = s.get(9, 4).parse().unwrap();
    s.b.pms.borrow_mut().enabled = false;
    s.run(200_000);
    s.property(3, 4, "200");
    s.property(2, 2, "0");
    s.run(80_000);
    s.property(2, 2, "1");
    s.property(3, 4, "-4004");
    assert!(s.get(9, 4).parse::<u32>().unwrap() < fast);
    s.b.pms.borrow_mut().enabled = true;
    s.run(130_000);
    s.property(2, 2, "0");
    s.property(3, 4, "200");
}

/// The Smartmi's: its motor has no supply of its own to look at.
pub fn powers_its_sensor() {
    powers_its_sensor_and_motor();
}

/// Stay stopped after closing the contact until a new power request.
pub fn contact_stop_during_a_particle_flood() {
    let mut u = Unit::running();
    let pms = u.transfer().pms.clone();
    pms.borrow_mut().period_ms = 32;
    u.run(1500);
    // Prove traffic immediately before the edge. On Elite the contact
    // also removes sensor power, so post-edge traffic is not required.
    let before = pms.borrow().frames_sent;
    u.run(160);
    assert!(pms.borrow().frames_sent >= before + 3, "no particle flood");
    u.door(true);
    u.run(50);
    assert_eq!(u.clock(), 0);
    u.run(1000);
    u.door(false);
    u.run(1500);
    assert_eq!(u.clock(), 0);
    assert_eq!(u.resets(), 0);
}

/// Supply preparation cannot consume the rotor's spin-up grace. Measure
/// from the first timer output, with no tach feedback at all.
pub fn rotor_receives_the_full_grace_after_supply_preparation() {
    let mut s = transfer_with_tag("meb1", |_| {});
    s.establish();
    s.run(3000);
    s.b.fan.borrow_mut().set_stalled(s.b.now_ps(), true);
    assert_eq!(s.set(2, 1, "true"), 0);
    for _ in 0..1000 {
        if s.clock() > 0 {
            break;
        }
        s.run(1);
    }
    assert!(s.clock() > 0);
    for elapsed in 1..=705 {
        s.run(10);
        if s.clock() == 0 {
            assert!(
                (699..=701).contains(&elapsed),
                "first stop after {} ms of drive",
                elapsed * 10
            );
            return;
        }
    }
    panic!("no stop after grace and stall window");
}
