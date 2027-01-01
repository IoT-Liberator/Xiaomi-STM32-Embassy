//! The 3H's settings EEPROM (24C64 on I2C1), read twice at start-up.
//! Verify write-back after changes and fault bit 5 of 91:3 for unusable images.
//!
//! The read-out takes about 0.9 s per 8 KiB pass at 100 kHz. Each wait that
//! spans it is marked and the measured time printed; see
//! CortexSim's docs/SCENARIO_TIMING.md.

mod harness;
use harness::{
    image::{slot_with_host, store_word, POWER_WORD},
    miio::reported_properties,
    sim::{MiioLink, Sim},
};

fn nv_should_not_be_written(s: &Sim) {
    assert_eq!(s.b.ee.borrow().data_writes, 0, "the EEPROM was written");
    assert_eq!(s.b.ee.borrow().write_cycles, 0, "a write cycle started");
}

/// Run until the log has `text`; the time it was found (ms).
fn wait_log(s: &mut Sim, text: &str, limit: u64) -> Option<u64> {
    let t0 = s.now_ms();
    while s.now_ms() - t0 < limit {
        s.run(100);
        if s.log_contains(text) {
            return Some(s.now_ms());
        }
    }
    None
}

fn digest(s: &Sim) -> String {
    format!("{:08x}", s.b.ee.borrow().digest())
}

#[test]
fn v17_air_bands_default_only_on_the_wire_until_an_explicit_write() {
    const GOOD: usize = 0x01f4;
    for (stored, good, band) in [
        (u32::MAX, 75, 2),
        (35, 75, 2),
        (36, 36, 2),
        (75, 75, 2),
        (114, 114, 1),
        (115, 75, 2),
    ] {
        let mut s = slot_with_host();
        store_word(&s.b, GOOD, stored);
        {
            let mut sensor = s.b.pms.borrow_mut();
            sensor.header = 0x44;
            sensor.pm25 = 100;
        }
        s.establish();
        s.run(4_000);
        assert!(s.log_contains("nv: recognised"));
        let reply = s.ask("down get_properties 3 6 13 4 13 6 13 8");
        assert_eq!(
            reply,
            format!(
                "result 3 6 0 100 13 4 0 \"35,{good},115,150,250\" 13 6 0 {good} 13 8 0 {band}"
            ),
            "stored threshold {stored}"
        );
        let reports = reported_properties(&s.host().lines);
        assert_eq!(
            reports.iter().rev().find(|r| r.0 == (13, 6)).map(|r| &r.1),
            Some(&good.to_string()),
            "threshold after restore"
        );
        assert!(!reports.iter().any(|r| matches!(r.0, (13, 4 | 8))));
        for (i, byte) in stored.to_le_bytes().into_iter().enumerate() {
            assert_eq!(s.b.ee.borrow().peek(GOOD + i), byte);
        }
        if stored == u32::MAX {
            assert_eq!(s.set(13, 6, "115"), -4005);
            s.run(500);
            nv_should_not_be_written(&s);
            let start = s.host().lines.len();
            s.change(13, 6, "114");
            s.run(1_000);
            assert_eq!(s.get(13, 8), "1");
            assert_eq!(s.b.ee.borrow().write_log, vec![(GOOD, vec![114, 0, 0, 0])]);
            let reports = reported_properties(&s.host().lines[start..]);
            assert!(reports.contains(&((13, 6), "114".into())));
            assert!(!reports.iter().any(|r| matches!(r.0, (13, 4 | 8))));
        }
    }
}

#[test]
fn the_whole_eeprom_is_read_twice_and_never_written() {
    let mut s = slot_with_host();
    {
        let mut e = s.b.ee.borrow_mut();
        for (a, v) in [
            (0x0000, 1),
            (0x0040, 2),
            (0x0203, 3),
            (0x1000, 4),
            (0x1FFF, 5),
        ] {
            e.poke(a, v);
        }
    }
    let d = digest(&s);
    s.establish();
    s.run(3000);
    let reads = s.b.ee.borrow().reads;
    eprintln!(
        "read transfers: {reads}, bytes {}",
        s.b.ee.borrow().read_bytes
    );
    assert!(reads >= 1024, "fewer read transfers than two passes");
    assert!(
        s.log_contains(&format!("nv: recognised digest={d}")),
        "digest of the loaded image differs: {:?}",
        s.log()
    );
    assert!(!s.fault_seen(32), "fault reported for a good EEPROM");
    nv_should_not_be_written(&s);
}

#[test]
fn a_blank_eeprom_is_reported_as_a_storage_fault() {
    let mut s = slot_with_host();
    s.b.ee.borrow_mut().blank();
    let d = digest(&s);
    s.establish();
    s.run(5000);
    assert!(s.fault_seen(32), "91:3 bit 5 missing");
    assert!(
        s.log_contains(&format!("nv: unrecognised digest={d}")),
        "blank image not logged as unrecognised"
    );
    nv_should_not_be_written(&s);
}

#[test]
fn a_read_glitch_is_caught_by_the_second_pass() {
    let mut s = slot_with_host();
    s.b.ee.borrow_mut().glitch_on_read = 100;
    let d = digest(&s);
    s.establish();
    // The third pass ends at ~3.8 s.
    let t = wait_log(&mut s, &format!("nv: recognised digest={d}"), 6000)
        .expect("digest of the loaded image differs");
    eprintln!("recognised after the glitch at {t} ms");
    assert!(
        s.b.ee.borrow().reads >= 1124,
        "too few read transfers after glitch"
    );
    assert!(!s.fault_seen(32), "fault reported after a recovered glitch");
    nv_should_not_be_written(&s);
}

#[test]
fn an_eeprom_that_never_reads_the_same_twice_is_a_storage_fault_and_the_bus_stays_in_use() {
    let mut s = slot_with_host();
    s.b.ee.borrow_mut().noisy = true;
    s.establish();
    s.run(8000);
    assert!(s.fault_seen(32), "91:3 bit 5 missing");
    s.run(5000);
    let (t, h) = (s.get(3, 8), s.get(3, 7));
    assert!(
        t == "21.5" && h == "40",
        "T/RH readings did not start after the read-out ({t}, {h})"
    );
    assert!(
        s.log_contains("nv: unreadable"),
        "unstable device not logged as unreadable"
    );
    let first_th = s
        .log()
        .iter()
        .find(|l| l.contains("th: first reading"))
        .cloned()
        .expect("no first T/RH reading");
    let secs: f64 = first_th.split_whitespace().next().unwrap().parse().unwrap();
    eprintln!("first T/RH reading at {secs} s");
    // The first reading comes in the pause
    // after the second read-out (~2.7 s): the start command goes out in
    // the first pause, the fetch a period later finds the bus taken.
    assert!(
        secs < 3.0,
        "T/RH polling waited for the read-out ({secs} s)"
    );
    nv_should_not_be_written(&s);
}

fn slow_start_with_saved_off() -> Sim {
    let mut s = slot_with_host();
    {
        let mut e = s.b.ee.borrow_mut();
        for offset in POWER_WORD..POWER_WORD + 4 {
            e.poke(offset, 0);
        }
        e.glitch_on_read = 100;
    }
    s.establish();
    s
}

#[test]
fn a_stored_off_never_runs_the_motor_even_with_a_slow_read_out() {
    let mut s = slow_start_with_saved_off();
    assert_eq!(s.get(2, 2), "false", "reported ON while reading settings");
    // The restore comes at ~3.8 s, so the
    // motor is watched until then and 1 s beyond.
    let mut restored_at = None;
    for _ in 0..600 {
        s.run(10);
        assert_eq!(
            s.clock(),
            0,
            "the motor ran before or despite the stored Off"
        );
        if restored_at.is_none() && s.now_ms().is_multiple_of(200) && s.log_contains("power=false")
        {
            restored_at = Some(s.now_ms());
        }
        if restored_at.is_some_and(|t| s.now_ms() >= t + 1000) {
            break;
        }
    }
    eprintln!("stored Off restored by {restored_at:?} ms");
    assert_eq!(
        s.episodes(),
        0,
        "the motor ran before or despite the stored Off"
    );
    assert!(
        s.log_contains("nv: load attempt 1 failed"),
        "the read-out was not delayed by a retry"
    );
    assert!(
        s.log_contains("power=false"),
        "the stored Off was not restored"
    );
    let power = s.b.host.values_since(2, 2, 0);
    assert!(
        power.iter().all(|v| v == "false"),
        "unexpected power reports: {power:?}"
    );
}

/// The link accepts an early ON, but fan demand still waits for the settings.
#[test]
fn an_early_on_command_starts_the_motor_only_after_read_out() {
    let mut s = slow_start_with_saved_off();
    assert_eq!(s.set(2, 2, "true"), 0);
    s.run(1500);
    assert!(
        !s.log_contains("nv: recognised"),
        "test did not overlap the EEPROM load"
    );
    assert_eq!(s.episodes(), 0, "the motor ran before settings were read");
    s.run(5000);
    assert!(
        s.log_contains("nv: recognised"),
        "the read-out never finished"
    );
    assert_eq!(s.get(2, 2), "true", "startup overwrote the command");
    assert!(s.clock() > 0, "the motor did not start after read-out");
    assert_eq!(
        s.b.ee.borrow().write_log,
        vec![(POWER_WORD, vec![1, 0, 0, 0])]
    );
}

/// As the original firmware does: off, in Auto.
#[test]
fn a_unit_without_usable_settings_starts_off() {
    type Damage = (&'static str, fn(&mut Sim));
    let damage: [Damage; 3] = [
        ("erased", |s| s.b.ee.borrow_mut().blank()),
        ("no value for on or off", |s| {
            s.b.ee.borrow_mut().poke(POWER_WORD + 1, 0x5A)
        }),
        ("unreadable", |s| s.b.ee.borrow_mut().noisy = true),
    ];
    for (what, spoil) in damage {
        let mut s = slot_with_host();
        spoil(&mut s);
        s.establish();
        s.run(8000);
        assert_eq!(
            s.get(2, 2),
            "false",
            "settings memory {what}: the unit is on"
        );
        assert_eq!(s.get(2, 5), "0", "settings memory {what}: not in Auto");
        assert_eq!(s.episodes(), 0, "settings memory {what}: the motor ran");
    }
}

#[test]
fn a_unit_with_an_unreadable_settings_memory_can_be_switched_on() {
    let mut s = slot_with_host();
    s.b.ee.borrow_mut().noisy = true;
    s.establish();
    s.run(8000);
    let reads = s.b.ee.borrow().reads;
    assert_eq!(
        s.set(2, 2, "true"),
        0,
        "settings memory unreadable: power on refused"
    );
    let started = (0..800).any(|_| {
        s.run(10);
        s.clock() > 0
    });
    assert!(
        started,
        "settings memory unreadable: the motor did not start"
    );
    assert_eq!(
        s.b.ee.borrow().reads,
        reads,
        "settings memory unreadable: it is still being read"
    );
}

/// A new filter supplies zero seconds for an erased use word. The binding
/// stays invalid until both the UID and use have been written.
#[test]
fn a_fitted_filter_tag_is_recorded_in_the_eeprom() {
    let mut s = slot_with_host();
    let uid = [0x04, 0x31, 0x41, 0x59, 0x26, 0x53, 0x58];
    s.b.rfid.as_ref().unwrap().borrow_mut().tag = Some(firmware_scenarios::devices::filter_tag(
        uid,
        firmware_scenarios::devices::Password::Any,
    ));
    s.establish();
    s.run(4000);
    let e = s.b.ee.borrow();
    eprintln!("EEPROM page writes: {:02x?}", e.write_log);
    let mut empty = vec![0xFF; 7];
    empty.push(0);
    let mut pending = uid.to_vec();
    pending.push(0);
    let mut committed = uid.to_vec();
    committed.push(0x5A);
    assert_eq!(
        e.write_log,
        [
            (0x0400, empty),
            (0x0400, pending),
            (0x0244, vec![0; 4]),
            (0x0400, committed)
        ]
    );
}

#[test]
fn an_off_command_during_the_read_out_wins_over_the_stored_on() {
    let mut s = slot_with_host();
    s.b.ee.borrow_mut().glitch_on_read = 100;
    s.establish();
    assert_eq!(s.set(2, 2, "false"), 0, "power off refused");
    assert!(
        !s.log_contains("nv: recognised"),
        "test did not overlap the EEPROM load"
    );
    s.run(6000);
    assert!(
        s.log_contains("nv: recognised"),
        "the read-out never finished"
    );
    assert_eq!(s.get(2, 2), "false", "startup overwrote the command");
    assert_eq!(s.episodes(), 0, "a stopped unit started the fan");
    assert_eq!(
        s.b.ee.borrow().write_log,
        vec![(POWER_WORD, vec![0; 4])],
        "power off was not saved"
    );
}

/// A valid marker from another family must not be repaired or overwritten,
/// even if the host requests a persistent change after the restore attempt.
#[test]
fn the_four_family_marker_prevents_settings_writes_on_the_slot_board() {
    let mut s = slot_with_host();
    for (offset, &byte) in b"smartmi_air_va2\0".iter().enumerate() {
        s.b.ee.borrow_mut().poke(0x20 + offset, byte);
    }
    let before = digest(&s);
    s.establish();
    s.run(5000);
    assert_ne!(s.get(91, 3).parse::<u32>().unwrap() & 32, 0);
    assert_eq!(s.get(2, 2), "false");
    assert_eq!(s.episodes(), 0);
    assert_eq!(s.set(2, 2, "true"), 0);
    s.run(2000);
    nv_should_not_be_written(&s);
    assert_eq!(digest(&s), before);
}

#[test]
fn raw_favorite_is_persisted_once_in_command_order() {
    const FAVORITE_WORD: usize = 0x0218;
    let mut s = slot_with_host();
    store_word(&s.b, FAVORITE_WORD, u32::MAX);
    s.establish();
    s.run(4_000);
    assert!(s.log_contains("nv: recognised"));
    nv_should_not_be_written(&s);

    // Preset zero explicitly replaces an erased word, even if its live
    // level is already the default.
    s.change(10, 10, "0");
    s.run(500);
    assert_eq!(s.get(10, 7), "390");

    // The last command owns the same slot. A raw RPM below the motor's
    // 388 RPM minimum remains 300 in the wire cache and EEPROM.
    assert_eq!(
        s.ask("down set_properties 10 10 3 10 7 300"),
        "result 10 10 0 10 7 0"
    );
    s.run(500);
    assert_eq!(s.get(10, 7), "300");
    s.change(10, 7, "301");
    s.run(500);
    assert_eq!(s.get(10, 7), "301");
    assert_eq!(
        s.ask("down set_properties 10 7 302 10 10 3"),
        "result 10 7 0 10 10 0"
    );
    s.run(500);
    assert_eq!(s.get(10, 7), "1200");
    assert_eq!(
        s.b.ee.borrow().write_log,
        [390u32, 300, 301, 1200].map(|rpm| (FAVORITE_WORD, rpm.to_le_bytes().to_vec()))
    );
}

#[test]
fn a_preset_accepted_during_boot_owns_the_raw_favorite_word() {
    const MODE: usize = 0x0040;
    const CHILD_LOCK: usize = 0x01E8;
    const AQI_GOOD: usize = 0x01F4;
    const FAVORITE_WORD: usize = 0x0218;
    const UNKNOWN: usize = 0x0301;
    let mut s = slot_with_host();
    for (address, value) in [
        (POWER_WORD, 0),
        (MODE, 6), // Favorite
        (CHILD_LOCK, 1),
        (AQI_GOOD, 114),
        (FAVORITE_WORD, 1001),
    ] {
        store_word(&s.b, address, value);
    }
    s.b.ee.borrow_mut().poke(UNKNOWN, 0x96);
    let mut expected = s.b.ee.borrow().image();
    expected[FAVORITE_WORD..FAVORITE_WORD + 4].copy_from_slice(&390u32.to_le_bytes());
    s.b.ee.borrow_mut().glitch_on_read = 100;
    s.establish();
    s.change(10, 10, "0");
    assert!(
        !s.log_contains("nv: recognised"),
        "request missed the boot read"
    );
    assert!(s.b.ee.borrow().write_log.is_empty());
    s.run(5_000);
    assert!(s.log_contains("nv: recognised"));
    const QUERY: &str = "down get_properties 2 2 2 5 7 1 13 6 10 7";
    const RESTORED: &str = "result 2 2 0 false 2 5 0 2 7 1 0 true 13 6 0 114 10 7 0 390";
    assert_eq!(s.ask(QUERY), RESTORED);
    assert_eq!(s.episodes(), 0);
    assert_eq!(
        s.b.ee.borrow().write_log,
        vec![(FAVORITE_WORD, 390u32.to_le_bytes().to_vec())]
    );
    let saved = s.b.ee.borrow().image();
    assert_eq!(saved, expected, "another EEPROM byte changed");

    let mut reboot = slot_with_host();
    reboot.b.ee.borrow_mut().load(&saved);
    reboot.establish();
    assert!(wait_log(&mut reboot, "nv: recognised", 6_000).is_some());
    assert_eq!(reboot.ask(QUERY), RESTORED);
    assert_eq!(reboot.episodes(), 0);
    nv_should_not_be_written(&reboot);
}
