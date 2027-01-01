//! A bad climate reading must never refresh the age of the last good one.
//! The SHT3x measures periodically. The SHT4x takes one sample on request.
use crate::harness::unit::{both, MiioLink, Setup, Slot, Transfer, Unit};

fn faults(u: &mut Unit) -> u32 {
    u.get(91, 3).parse().unwrap()
}

fn readings(u: &mut Unit) -> [String; 2] {
    [u.ids().temperature, u.ids().humidity].map(|(s, p)| u.get(s, p))
}

fn configure_sample(
    u: &mut Unit,
    temp_deci_c: i32,
    rh_permille: u32,
    silent: bool,
    corrupt: bool,
) -> u64 {
    macro_rules! configure {
        ($device:expr) => {{
            let mut sensor = $device.borrow_mut();
            sensor.corrupt_crc = corrupt;
            sensor.silent = silent;
            sensor.temp_deci_c = temp_deci_c;
            sensor.rh_permille = rh_permille;
            sensor.frames_read
        }};
    }
    match &mut u.board {
        Slot(s) => configure!(s.b.sht),
        Transfer(s) => match &s.b.sht3x {
            Some(device) => configure!(device),
            None => configure!(s.b.sht4x.as_ref().unwrap()),
        },
    }
}

pub fn temperature_and_humidity_follow_the_sensor_units() {
    let mut u = Unit::new(Setup::default());
    // The pinned sensor models encode these physical stimuli into raw words.
    // Preserve each factory conversion's rounding when comparing wire values:
    // periodic SHT3x, Elite's fixed-point SHT4x scale, and whole-percent SHT4x.
    let values = match u.id {
        "mb3" | "za1" => [["23.4", "46"], ["-5.7", "80"]],
        "meb1" => [["23.3", "46"], ["-5.6", "80"]],
        "mb5" | "vb4" => [["23.4", "45"], ["-5.6", "80"]],
        _ => unreachable!("missing climate conversion fixture for {}", u.id),
    };
    for ((temp, rh), expected) in [(234, 456), (-57, 801)].into_iter().zip(values) {
        let start = configure_sample(&mut u, temp, rh, false, false);
        u.run(4000);
        let end = configure_sample(&mut u, temp, rh, false, false);
        assert!(end > start, "no new sensor conversion");
        assert_eq!(readings(&mut u), expected);
        assert_eq!(faults(&mut u) & 8, 0);
    }
    assert_eq!(u.resets(), 0);
}

fn rejected(silent: bool) {
    let mut u = Unit::new(Setup::default());
    u.on();
    let before = readings(&mut u);
    assert_eq!(faults(&mut u) & 8, 0);
    let count = configure_sample(&mut u, 300, 700, silent, !silent);
    // A previous sample may remain visible until the five-second freshness limit.
    for _ in 0..14 {
        u.run(500);
        for (sample, valid) in readings(&mut u).iter().zip(&before) {
            assert!(
                sample == valid || sample == "-4004",
                "corrupt reading reported: {sample}"
            );
        }
    }
    assert_eq!(readings(&mut u), ["-4004", "-4004"], "stale climate values");
    assert_eq!(faults(&mut u) & 8, 8, "climate fault missing");
    let end = configure_sample(&mut u, 300, 700, false, false);
    if !silent {
        assert!(end > count, "no corrupt frame reached the controller");
    }
    u.run(4000);
    assert_eq!(faults(&mut u) & 8, 0);
    let after = readings(&mut u);
    assert_ne!(before, after);
    assert!(after
        .iter()
        .all(|v| v.parse::<f32>().is_ok_and(|n| n > 0.0)));
    assert_eq!(u.resets(), 0);
}

pub fn corrupt_climate_frames_expire_and_valid_measurements_resume() {
    rejected(false);
}

pub fn a_silent_climate_sensor_raises_and_clears_the_fault() {
    rejected(true);
}

pub fn periodic_measurement_resumes_after_the_sensor_loses_its_mode() {
    let mut u = Unit::new(Setup::default());
    let sensor = match &mut u.board {
        Slot(slot) => slot.b.sht.clone(),
        Transfer(transfer) => transfer.b.sht3x.clone().expect("periodic climate sensor"),
    };
    let starts = sensor.borrow().start_commands;
    assert!(starts > 0);
    let before = readings(&mut u);
    sensor.borrow_mut().lose_mode();
    sensor.borrow_mut().temp_deci_c = 300;
    u.run(8000);
    assert!(
        sensor.borrow().start_commands > starts,
        "periodic mode was not restarted"
    );
    assert_eq!(faults(&mut u) & 8, 0);
    let recovered = readings(&mut u);
    assert_ne!(recovered[0], before[0]);

    // Losing the mode causes a bus refusal. Bad checksums keep the bus
    // responsive and exercise the separate three-frame restart policy.
    let starts = sensor.borrow().start_commands;
    let frames = sensor.borrow().frames_read;
    sensor.borrow_mut().corrupt_crc = true;
    sensor.borrow_mut().temp_deci_c = 250;
    for _ in 0..60 {
        u.run(100);
        if sensor.borrow().start_commands > starts {
            break;
        }
    }
    assert_eq!(
        sensor.borrow().start_commands,
        starts + 1,
        "no periodic restart after rejected frames"
    );
    assert_eq!(sensor.borrow().frames_read - frames, 3);
    sensor.borrow_mut().corrupt_crc = false;
    u.run(3000);
    assert_eq!(faults(&mut u) & 8, 0);
    let restored = readings(&mut u);
    assert_ne!(restored[0], recovered[0]);
    assert_eq!(restored[1], recovered[1]);
    assert_eq!(u.resets(), 0);
}

pub fn a_blocked_second_bus_leaves_storage_working_and_recovers() {
    let mut u = Unit::silent(Setup::default());
    let bus = u.buses()[1];
    both!(u, b => b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, bus, u32::MAX));
    u.run(8000);
    let sound = u.ids().sound;
    let original = u.get(sound.0, sound.1);
    let writes = both!(u, b => b.ee.borrow().data_writes);
    let wanted = if original == "true" { "false" } else { "true" };
    assert!(u.keeps(sound, wanted));
    u.run(3000);
    assert!(both!(u, b => b.ee.borrow().data_writes) > writes);
    assert_eq!(faults(&mut u) & 32, 0, "storage fault on a separate bus");
    let temperature = u.ids().temperature;
    if u.id == "mb3" {
        assert!(u.number(temperature).is_some());
    } else {
        assert_eq!(faults(&mut u) & 8, 8);
        assert!(u.number(temperature).is_none());
    }
    both!(u, b => b.mcu.sys.p.f4.i2c_hold(&b.mcu.sys, bus, 0));
    if let Slot(s) = &mut u.board {
        let before = s.b.touch.borrow().status_reads;
        s.touch(true);
        s.run(200);
        s.touch(false);
        s.run(500);
        assert!(s.b.touch.borrow().status_reads > before);
    }
    u.run(8000);
    assert_eq!(faults(&mut u) & (8 | 32), 0);
    assert!(u.number(temperature).is_some());
    assert_eq!(u.get(sound.0, sound.1), wanted);
    assert_eq!(u.resets(), 0);
}

/// A missing part at startup must not produce a plausible temperature,
/// inhibit the safety loop or require a second boot when it answers.
pub fn a_climate_sensor_silent_from_boot_joins_without_a_reset() {
    let mut u = Unit::silent(Setup::default());
    configure_sample(&mut u, 300, 700, true, false);
    u.run(8000);
    assert_eq!(u.get(91, 1), "1");
    assert_eq!(readings(&mut u), ["-4004", "-4004"]);
    assert_eq!(faults(&mut u) & 8, 8);
    u.on();
    assert!(u.clock() > 0);
    configure_sample(&mut u, 300, 700, false, false);
    u.run(5000);
    let [t, rh] = readings(&mut u);
    assert_eq!(t, "30.0");
    assert_eq!(rh, "70");
    assert_eq!(faults(&mut u) & 8, 0);
    assert_eq!(u.resets(), 0);
}
