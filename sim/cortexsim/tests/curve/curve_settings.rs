//! Curve reporting and lifetime on all models, and the adjustable 3H speed table.

use crate::harness::{image::slot_with_host, profile::{hz, FIRST_START_MS}, sim::{Machine, MiioLink}};

use crate::harness::unit::{Unit, both};

fn fields(s: &mut impl MiioLink) -> Vec<String> {
    s.get(91, 30).trim_matches('"').split(',').map(str::to_owned).collect()
}

/// Bit 2 of 91:2 is there from the first answer on, before the EEPROM is read.
pub fn the_curve_is_offered_from_the_start_and_waits_for_its_parameters() {
    let mut s = slot_with_host();
    s.establish();
    assert!(s.now_ms() < 1500);
    assert_ne!(s.get(91, 2).parse::<u32>().unwrap() & 2, 0, "capability bit 2 missing");
    let f = fields(&mut s);
    assert_eq!((f.len(), f[4].as_str()), (16, "0"), "fields {f:?}");
}

pub fn a_curve_write_is_applied_and_reported() {
    let mut s = Unit::startup();
    s.establish();
    let since = s.now_ms();
    assert_eq!(s.set(91, 31, "\"0,3,120,5,4\""), 0, "SetCurve refused");
    s.run(1000);
    let reports = s.host().values_since(91, 30, since);
    assert!(reports.iter().any(|r| r.contains(",1,3,120,5,4,")), "91:30 not reported with the new parameters: {reports:?}");
    let accepted = fields(&mut s);
    for bad in ["0,0,100,0,5", "0,1,59,0,5", "0,1,100,41,5", "0,1,100,0,6", "2,1,100,0,5"] {
        assert_eq!(s.set(91, 31, &format!("\"{bad}\"")), -4005, "the curve took {bad}");
    }
    assert_eq!(&fields(&mut s)[4..13], &accepted[4..13], "invalid request changed the curve");
}

/// The first set brings a report that says the curve is in use, and a switch on
/// a condition is taken from then on. After a restart of this controller alone
/// the parameters are gone, and the host has to send them again.
pub fn the_first_write_puts_the_curve_in_use_until_a_restart() {
    let mut s = Unit::fresh();
    s.establish();
    s.run(FIRST_START_MS);
    for _ in 0..2 {
        let ids = s.ids();
        if s.get(ids.power.0, ids.power.1) == "false" {
            s.on();
        }
        let f = fields(&mut s);
        assert_eq!((f[4].as_str(), f[5].as_str(), f[9].as_str()), ("0", "0", "0"), "fields {f:?}");
        let since = s.now_ms();
        assert_eq!(s.set(91, 31, "\"0,7,100,0,5\""), 0);
        assert_eq!(s.set(91, 31, "\"1,8,100,0,1\""), 0);
        s.run(1000);
        let reports = s.host().values_since(91, 30, since);
        let in_use = |r: &String| r.trim_matches('"').split(',').nth(4) == Some("1");
        let first = reports.iter().find(|r| in_use(r)).unwrap_or_else(|| panic!("never reported in use: {reports:?}"));
        assert!(first.contains(",1,7,100,0,5,"), "{first}");
        let generation = fields(&mut s)[2].clone();
        assert_eq!(s.set(91, 32, &format!("\"1,{generation},1,8,0\"")), 0, "switch refused");
        s.run(300);
        assert_eq!(s.get(ids.mode.0, ids.mode.1), "1", "not in Sleep");
        // SCB.AIRCR: a reset that the firmware did not ask for.
        let resets = s.resets();
        both!(s, b => {
            let sys = &b.mcu.sys;
            sys.p.probe_write(sys, 0xE000_ED0C, 4, 0x05FA_0004);
        });
        s.run(4000);
        assert_eq!(s.resets(), resets + 1);
        assert_eq!(s.get(91, 1), "1");
    }
}

/// A new sleep speed of the unit moves the first anchor of a running curve.
pub fn the_curve_follows_the_speeds_of_the_unit() {
    let mut s = slot_with_host();
    s.b.pms.borrow_mut().pm25 = 0;
    // The six level speeds, slots 0x45 to 0x4A.
    for (i, rpm) in [390u32, 770, 1300, 1600, 1900, 2150].into_iter().enumerate() {
        for (j, b) in rpm.to_le_bytes().into_iter().enumerate() {
            s.b.ee.borrow_mut().poke(0x0200 + 4 * i + j, b);
        }
    }
    s.establish();
    s.run(FIRST_START_MS);
    assert_eq!(s.set(91, 31, "\"0,1,100,0,5\""), 0);
    s.run(35_000);
    assert_eq!(s.clock(), hz::LOWEST);
    assert_eq!(s.set(10, 6, "600"), 0, "sleep speed refused");
    s.run(20_000);
    assert_eq!(s.clock(), 150, "the first anchor did not follow");
}

/// The speeds of the original for each PM2.5, up and down, with an empty
/// memory and with one that has another second limit and other speeds. Where ours differs
/// on purpose its speed is the third value.
pub fn auto_steps_are_those_of_the_original() {
    let same = |pm: u16, hz: u32| (pm, hz, hz);
    let empty = vec![
        same(6, 97), same(14, 97), same(24, 165), same(14, 165), same(40, 165), same(45, 192), same(72, 192), same(78, 192),
        same(92, 325), same(112, 325), same(153, 400), same(267, 537), same(245, 537), same(172, 475), same(147, 475), same(135, 400),
        same(67, 192), same(518, 537), same(30, 165), same(518, 537), same(35, 165), same(518, 537), (14, 537, 165), same(6, 97), (40, 97, 165), same(6, 97), (72, 97, 165), same(6, 97),
    ];
    let other = vec![
        same(6, 100), same(14, 100), same(24, 165), same(14, 165), same(40, 165), same(51, 225), same(56, 225), same(61, 225),
        same(78, 300), same(61, 300), same(56, 300), same(51, 225), same(89, 300), same(304, 525), same(61, 375), (14, 375, 165),
        same(6, 100), (40, 100, 165), same(6, 100), (56, 100, 165), same(6, 100),
    ];
    // The first ones again from an H42 sensor, by what it sends.
    let converted: Vec<_> = [10, 24, 40, 24, 64, 72, 112, 120, 140, 168, 224, 360, 336, 248, 216, 200, 104].into_iter().zip(&empty).map(|(raw, step)| (raw, step.1, step.2)).collect();
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let runs = [("empty", 0x44, false, empty), ("other", 0x44, true, other), ("empty, H42,", 0x42, false, converted)].map(|(name, header, stored, steps)| {
            scope.spawn(move || {
                let mut s = slot_with_host();
                if stored {
                    let mut memory = s.b.ee.borrow_mut();
                    let mut word = |at: usize, v: u32| v.to_le_bytes().into_iter().enumerate().for_each(|(i, b)| memory.poke(at + i, b));
                    word(0x1F4, 60);
                    for (i, rpm) in [400, 900, 1200, 1500, 1800, 2100].into_iter().enumerate() {
                        word(0x200 + 4 * i, rpm);
                    }
                    for (i, b) in b"smartmi_air_ma4\0".iter().enumerate() {
                        memory.poke(0x20 + i, *b);
                    }
                }
                // H44 readings are taken as they are.
                s.b.pms.borrow_mut().header = header;
                s.b.set_pm25(steps[0].0);
                s.establish();
                s.set(2, 2, "true");
                s.set(2, 5, "0");
                crate::speeds::verify_auto(&mut s, steps, 12_500)
                    .err().map(|failure| format!("{name} memory, {failure}"))
            })
        });
        runs.into_iter().filter_map(|run| run.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "wrong steps: {wrong:?}");
}
