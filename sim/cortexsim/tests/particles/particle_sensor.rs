//! The particle sensor: its supply, its three kinds, and a sensor that has gone silent.

use crate::harness::{image::transfer_with_tag, sim::MiioLink};

pub fn reads_particles_through_the_sensor_line() {
    let id = crate::harness::image::board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    s.run(9000);
    let asleep = s.b.pms.borrow().frames_sent;
    s.run(10_000);
    assert_eq!(s.b.pms.borrow().frames_sent, asleep, "the sensor runs while the unit is off");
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
    let id = crate::harness::image::board_id();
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
        assert!((270..=350).contains(&lead), "supply {lead} ms ahead of the clock");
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

/// PM1.0, PM10, the sensor's fan and its kind. The 4 and 4 Pro take all three kinds.
pub fn names_its_particle_sensor() {
    let id = crate::harness::image::board_id();
    let mut s = transfer_with_tag(id, |_| {});
    {
        let mut p = s.b.pms.borrow_mut();
        (p.header, p.pm1, p.pm25, p.pm10, p.words[0]) = (0x44, 7, 12, 21, 9);
    }
    s.establish();
    s.set(2, 1, "true");
    s.run(5000);
    for (piid, value) in [(14, "\"H44\""), (10, "7"), (11, "21"), (12, "-4004"), (13, "-4004"), (2, "103")] {
        s.property(91, piid, value);
    }
    if !s.is_4_or_4_pro() {
        return;
    }
    s.b.pms.borrow_mut().header = 0x42;
    s.run(5000);
    for (piid, value) in [(14, "\"H42\""), (10, "7"), (11, "21"), (12, "9"), (2, "111")] {
        s.property(91, piid, value);
    }
    {
        let mut p = s.b.pms.borrow_mut();
        (p.header, p.pm25) = (0x43, 300);
    }
    // Three questions, a second of low line, then its calibration of 1.15 is out.
    s.run(12_000);
    for (piid, value) in [(14, "\"H43\""), (10, "-4004"), (11, "-4004"), (12, "-4004"), (13, "\"00000001000200030004\""), (2, "115")] {
        s.property(91, piid, value);
    }
    s.property(3, 4, "260");
    assert_eq!(s.b.pms.borrow().requests, 3);
    s.run(20_000);
    assert_eq!(s.b.pms.borrow().requests, 3, "asked again");
    s.property(2, 2, "0");
}

/// A dark display lets the sensor sleep: it may not hide a dead one.
pub fn notices_a_dead_sensor_in_the_dark() {
    let id = crate::harness::image::board_id();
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
