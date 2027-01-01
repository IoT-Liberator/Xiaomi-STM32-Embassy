//! Curve reporting and lifetime on all models, and the adjustable 3H speed table.

use firmware_scenarios::assembly::AfterReset;

use crate::harness::{
    image::{slot_with, slot_with_clean_air, slot_with_host},
    profile::FIRST_START_MS,
    sim::{MiioLink, Sim},
    unit::Unit,
};

fn fields(s: &mut impl MiioLink) -> Vec<String> {
    s.get(91, 30)
        .trim_matches('"')
        .split(',')
        .map(str::to_owned)
        .collect()
}

/// Bit 2 of 91:2 is there from the first answer on, before the EEPROM is read.
pub fn the_default_curve_is_offered_from_the_start() {
    let mut s = slot_with_host();
    s.establish();
    assert!(s.now_ms() < 1500);
    assert_ne!(
        s.get(91, 2).parse::<u32>().unwrap() & 2,
        0,
        "capability bit 2 missing"
    );
    let f = fields(&mut s);
    assert_eq!((f.len(), f[4].as_str()), (16, "1"), "fields {f:?}");
}

pub fn a_curve_write_is_applied_and_reported() {
    let mut s = Unit::startup();
    s.establish();
    assert_ne!(
        s.get(91, 2).parse::<u32>().unwrap() & 2,
        0,
        "curve capability missing"
    );
    let default = fields(&mut s);
    assert_eq!(
        (default.len(), default[4].as_str()),
        (16, "1"),
        "fields {default:?}"
    );
    let since = s.now_ms();
    assert_eq!(s.set(91, 31, "\"0,3,120,5,4\""), 0, "SetCurve refused");
    s.run(1000);
    let reports = s.host().values_since(91, 30, since);
    assert!(
        reports.iter().any(|r| r.contains(",1,3,120,5,4,")),
        "91:30 not reported with the new parameters: {reports:?}"
    );
    let accepted = fields(&mut s);
    for bad in [
        "0,0,100,0,5",
        "0,1,59,0,5",
        "0,1,100,41,5",
        "0,1,100,0,6",
        "2,1,201,0,5",
        "2,0,100,0,5",
        "3,1,100,0,5",
    ] {
        assert_eq!(
            s.set(91, 31, &format!("\"{bad}\"")),
            -4005,
            "the curve took {bad}"
        );
    }
    assert_eq!(
        &fields(&mut s)[4..13],
        &accepted[4..13],
        "invalid request changed the curve"
    );
}

/// A host set replaces the boot defaults and enables conditional switches at that
/// revision. An MCU restart returns both sets to the boot defaults.
pub fn host_parameters_expire_at_restart() {
    let mut s = Unit::fresh();
    s.establish();
    s.run(FIRST_START_MS);
    for _ in 0..2 {
        let ids = s.ids();
        if s.get(ids.power.0, ids.power.1) == "false" {
            s.on();
        }
        let f = fields(&mut s);
        assert_eq!(
            f[4..13],
            ["1", "0", "100", "0", "5", "0", "100", "0", "0"],
            "fields {f:?}",
        );
        let since = s.now_ms();
        assert_eq!(s.set(91, 31, "\"0,7,100,0,5\""), 0);
        assert_eq!(s.set(91, 31, "\"1,8,100,0,1\""), 0);
        s.run(1000);
        let reports = s.host().values_since(91, 30, since);
        assert!(
            reports.iter().any(|r| r.contains(",1,7,100,0,5,")),
            "{reports:?}"
        );
        let generation = fields(&mut s)[2].clone();
        assert_eq!(
            s.set(91, 32, &format!("\"1,{generation},1,8,0\"")),
            0,
            "switch refused"
        );
        s.run(300);
        assert_eq!(s.get(ids.mode.0, ids.mode.1), "1", "not in Sleep");
        // SCB.AIRCR: a reset that the firmware did not ask for.
        let resets = s.resets();
        {
            let b = &mut s.board.b;
            let sys = &b.mcu.sys;
            sys.p.probe_write(sys, 0xE000_ED0C, 4, 0x05FA_0004);
        };
        s.run(4000);
        assert_eq!(s.resets(), resets + 1);
        assert_eq!(s.get(91, 1), "1");
    }
}

fn seed_factory_speed_table(s: &Sim) {
    // The six level speeds, slots 0x45 to 0x4A.
    for (i, rpm) in [390u32, 770, 1300, 1600, 1900, 2150]
        .into_iter()
        .enumerate()
    {
        for (j, b) in rpm.to_le_bytes().into_iter().enumerate() {
            s.b.ee.borrow_mut().poke(0x0200 + 4 * i + j, b);
        }
    }
}

/// A new sleep speed of the unit moves the first anchor of a running curve.
pub fn the_curve_follows_the_speeds_of_the_unit() {
    let mut s = slot_with_clean_air();
    seed_factory_speed_table(&s);
    s.establish();
    s.run(FIRST_START_MS);
    assert_eq!(s.set(91, 31, "\"0,1,100,0,5\""), 0);
    s.run(35_000);
    assert_eq!(s.clock(), 97);
    assert_eq!(s.set(10, 6, "600"), 0, "sleep speed refused");
    s.run(20_000);
    assert_eq!(s.clock(), 150, "the first anchor did not follow");
}

/// The 3H scales Auto over the saved 400–2100 RPM range. At 35 µg/m³,
/// 400 + (2100 - 400) × 680/1230 rounds to 1340 RPM, or 335 Hz. The stored AQI
/// limit and intermediate 1200 RPM must not move this anchor.
pub fn the_curve_uses_calibrated_speeds_and_common_limits() {
    let mut s = slot_with_host();
    {
        let mut memory = s.b.ee.borrow_mut();
        let mut word = |at: usize, value: u32| {
            for (index, byte) in value.to_le_bytes().into_iter().enumerate() {
                memory.poke(at + index, byte);
            }
        };
        word(0x1f4, 60);
        for (index, rpm) in [400, 900, 1200, 1500, 1800, 2100].into_iter().enumerate() {
            word(0x200 + 4 * index, rpm);
        }
        for (index, byte) in b"smartmi_air_ma4\0".iter().enumerate() {
            memory.poke(0x20 + index, *byte);
        }
    }
    {
        let mut particles = s.b.pms.borrow_mut();
        particles.header = 0x44;
        particles.pm25 = 35;
    }
    s.establish();
    s.run(FIRST_START_MS);
    assert_eq!(s.set(2, 2, "true"), 0);
    s.run(35_000);
    let report = fields(&mut s);
    assert_eq!(
        report[13..16],
        ["350", "1340", "1340"],
        "wrong calibrated curve at 35: {report:?}"
    );
    assert_eq!(s.clock(), 335);
}

/// v17 stores individually valid levels even when they cannot drive the motor as a table.
pub fn v17_keeps_individual_speed_writes_until_the_table_is_valid() {
    let mut s = slot_with(|options| options.after_reset = AfterReset::Boot);
    s.b.pms.borrow_mut().pm25 = 0;
    seed_factory_speed_table(&s);
    s.establish();
    s.run(FIRST_START_MS);
    assert_eq!(s.get(10, 4), "1300");
    assert_eq!(
        s.set(10, 4, "1299"),
        -4003,
        "the intermediate Auto step is read-only"
    );
    s.change(10, 6, "600");
    s.run(20_000);
    assert_eq!(s.get(10, 6), "600");
    assert_eq!(&fields(&mut s)[14..16], ["600", "600"]);
    assert_eq!(s.clock(), 150, "valid calibration did not reach the motor");

    // Level one is one RPM above the next Auto step. Keep the stored values distinct.
    s.change(10, 5, "1301");
    s.run(2_000);
    assert_eq!(s.get(10, 5), "1301");
    assert_eq!(s.get(10, 4), "1300");
    assert_eq!(&fields(&mut s)[14..16], ["600", "600"]);
    assert_eq!(s.clock(), 150, "invalid ordering replaced the active table");

    let sys = &s.b.mcu.sys;
    sys.p.probe_write(sys, 0xE000_ED0C, 4, 0x05FA_0004);
    s.run(FIRST_START_MS);
    assert_eq!(s.b.reset_log.len(), 1);
    s.establish();
    s.run(20_000);
    assert_eq!(s.get(10, 6), "600", "saved sleep speed was reset");
    assert_eq!(s.get(10, 5), "1301", "saved level one was reset");
    assert_eq!(s.get(10, 4), "1300", "saved Auto step was changed");
    assert_eq!(&fields(&mut s)[14..16], ["390", "390"]);
    assert_eq!(
        s.clock(),
        97,
        "invalid stored table did not use factory speeds"
    );

    // One RPM below the next Auto step restores the calibrated sleep anchor.
    s.change(10, 5, "1299");
    s.run(20_000);
    assert_eq!(s.get(10, 5), "1299");
    assert_eq!(s.get(10, 4), "1300");
    assert_eq!(&fields(&mut s)[14..16], ["600", "600"]);
    assert_eq!(
        s.clock(),
        150,
        "repair did not enable the stored calibration"
    );
}

pub fn v17_favorite_batch_applies_writes_in_wire_order() {
    let mut s = slot_with(|options| options.after_reset = AfterReset::Boot);
    s.establish();
    s.run(FIRST_START_MS);
    s.change(10, 10, "4");
    assert_eq!(s.get(10, 10), "4");

    assert_eq!(
        s.ask("down set_properties 10 10 3 10 7 1001"),
        "result 10 10 0 10 7 0"
    );
    let custom = (s.get(10, 7), s.get(10, 10));

    s.change(10, 10, "3");
    let explicit_level = (s.get(10, 7), s.get(10, 10));

    s.change(10, 10, "4");
    assert_eq!(
        s.ask("down set_properties 10 7 1001 10 10 3"),
        "result 10 7 0 10 10 0"
    );
    let reversed = (s.get(10, 7), s.get(10, 10));

    s.change(10, 10, "4");
    assert_eq!(
        s.ask("down set_properties 10 10 3 10 7 1001"),
        "result 10 10 0 10 7 0"
    );
    s.run(2_000);
    let sys = &s.b.mcu.sys;
    sys.p.probe_write(sys, 0xE000_ED0C, 4, 0x05FA_0004);
    s.run(FIRST_START_MS);
    assert_eq!(s.b.reset_log.len(), 1);
    s.establish();
    let restored = (s.get(10, 7), s.get(10, 10));

    assert_eq!(
        [custom, explicit_level, reversed, restored].map(|(rpm, index)| format!("{rpm}:{index}")),
        // The wire exposes a valid preset instead of the internal sentinel
        // for an unlisted speed. Only the RPM survives reset, not that preset.
        ["1001:3", "1200:3", "1200:3", "1001:0"],
        "Favorite RPM:index after forward batch, explicit level, reverse batch, and reboot"
    );
}
