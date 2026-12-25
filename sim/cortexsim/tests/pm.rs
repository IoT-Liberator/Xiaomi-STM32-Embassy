//! The particulate sensor on USART6 through Air
//! telemetry (3:6), the Auto speed table, the parser and the 91:3 bit 2
//! fault.

mod common;
use common::*;


fn wait_for_air(s: &mut Sim, value: u32, limit: u64, failure: &str) {
    match s.host_wait_value(3, 6, &value.to_string(), limit, 200) {
        Ok(t) => eprintln!("3:6 = {value} after {t} ms"),
        Err(e) => panic!("{failure}: {e}"),
    }
}

fn near(clock: u32, expected: u32) -> bool {
    clock > 0 && clock.abs_diff(expected) <= 1
}

fn clock_stays(s: &mut Sim, expected: u32, duration: u64, failure: &str) {
    let mut t = 0;
    while t < duration {
        s.host_run(50);
        t += 50;
        let c = s.clock();
        let ok = if expected == 0 { c == 0 } else { near(c, expected) };
        assert!(ok, "{failure} (clock {c})");
    }
}

fn wait_for_clock_near(s: &mut Sim, expected: u32, max_ms: u64, failure: &str) -> u64 {
    let mut t = 0;
    while t < max_ms {
        s.host_run(10);
        t += 10;
        if near(s.clock(), expected) {
            return t;
        }
    }
    panic!("{failure} (clock {})", s.clock());
}

fn wait_for_mask_bit(s: &mut Sim, bit: u32, expected: u32, limit: u64, failure: &str) {
    let t0 = s.host_now();
    while s.host_now() - t0 < limit {
        let m: u32 = s.host_get(91, 3).parse().unwrap();
        if m & bit == expected {
            eprintln!("91:3 bit {bit} = {expected} after {} ms", s.host_now() - t0);
            return;
        }
        s.host_run(100);
    }
    panic!("{failure}");
}

fn set_pm(s: &Sim, raw: u16) {
    s.b.pms.borrow_mut().pm25 = raw;
}

// The first motor start is ~2.4 s after boot (EEPROM read-out at
// 100 kHz and the boot logo, CortexSim's docs/SCENARIO_TIMING.md); waits that span it get 2 s more.
const BOOT_EXTRA_MS: u64 = 2000;
// While its speed fits, Auto looks at the air every ten seconds.
const LOOK_MS: u64 = 10_000;

#[test]
fn pm_reading_reaches_air_telemetry() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    wait_for_air(&mut s, 54, 2500, "telemetry: initial Air reading missing");
    set_pm(&s, 63);
    wait_for_air(&mut s, 39, 2500, "telemetry: PM 39 missing");
}

#[test]
fn header_0x42_readings_are_corrected_over_the_whole_range() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    set_pm(&s, 2300);
    wait_for_air(&mut s, 999, 2500, "correction: raw 2300 not reported as 999");
    set_pm(&s, 300);
    wait_for_air(&mut s, 215, 2500, "correction: raw 300 not reported as 215");
    set_pm(&s, 20000);
    wait_for_air(&mut s, 999, 2500, "correction: raw 20000 not capped at 999");
    set_pm(&s, 1);
    wait_for_air(&mut s, 1, 2500, "correction: raw 1 not reported as 1");
    s.b.pms.borrow_mut().header = 0x43;
    set_pm(&s, 300);
    wait_for_air(&mut s, 300, 2500, "correction: header 0x43 was corrected");
}

#[test]
fn auto_mode_follows_pm25_steps() {
    let Some(mut s) = prepare_link() else { return };
    let mut first = true;
    for (value, speed) in [(10, 97), (100, 192), (160, 325), (300, 475), (2300, 537), (0, 97)] {
        set_pm(&s, value);
        s.host_run(1100);
        let limit = 1900 + if first { BOOT_EXTRA_MS } else { LOOK_MS };
        first = false;
        wait_for_clock_near(&mut s, speed, limit, &format!("auto: wrong clock for PM {value}"));
    }
}

#[test]
fn corrupt_frames_are_ignored() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    set_pm(&s, 10);
    wait_for_clock_near(&mut s, 97, 3000, "checksum: initial speed not reached");
    let since = s.host_now();
    s.b.pms.borrow_mut().corrupt_checksum = true;
    set_pm(&s, 300);
    // Long enough for Auto to look at the air once more.
    for _ in 0..(LOOK_MS + 3000) / 50 {
        s.host_run(50);
        assert!(s.clock().abs_diff(97) <= 1, "checksum: clock changed on corrupt frames");
    }
    assert!(!s.b.host.values_since(3, 6, since).contains(&"215".to_string()), "checksum: corrupt PM appeared in 3:6");
    s.b.pms.borrow_mut().corrupt_checksum = false;
    wait_for_clock_near(&mut s, 475, 3000 + LOOK_MS, "checksum: valid reading did not recover");
}

#[test]
fn sensor_silence_falls_back_to_the_no_reading_speed() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    set_pm(&s, 300);
    wait_for_clock_near(&mut s, 475, 3000, "stale: initial speed not reached");
    s.b.pms.borrow_mut().enabled = false;
    for _ in 0..7 {
        clock_stays(&mut s, 475, 500, "stale: reading expired too early");
    }
    let (mut air, mut clock) = (false, false);
    let t0 = s.host_now();
    while s.host_now() - t0 < 3000 && !(air && clock) {
        clock |= s.clock() == 97;
        air |= s.host_get(3, 6) == "-4004";
        if !(air && clock) {
            s.host_run(100);
        }
    }
    assert!(clock, "stale: no-reading speed not reached");
    assert!(air, "stale: 3:6 still has a value");
    s.b.pms.borrow_mut().enabled = true;
    wait_for_clock_near(&mut s, 475, 3000, "stale: sensor did not recover");
}

#[test]
fn parser_resynchronises_after_garbage_and_a_truncated_frame() {
    let Some(mut s) = prepare_link() else { return };
    set_pm(&s, 10);
    wait_for_clock_near(&mut s, 97, 3000 + BOOT_EXTRA_MS, "parser: initial speed not reached");
    let now = s.b.now_ps();
    s.b.pms.borrow_mut().send_garbage(now, 7);
    s.b.pms.borrow_mut().send_truncated(now, 20);
    set_pm(&s, 200);
    wait_for_clock_near(&mut s, 400, 3500 + LOOK_MS, "parser: did not resynchronise");
}

#[test]
fn all_three_header_kinds_are_accepted() {
    let Some(mut s) = prepare_link() else { return };
    s.b.pms.borrow_mut().header = 0x43;
    // The same speed before and after the identity gives the calibration: 100 and 86.
    set_pm(&s, 100);
    wait_for_clock_near(&mut s, 325, 3000 + BOOT_EXTRA_MS, "headers: 0x43 was not accepted");
    s.b.pms.borrow_mut().header = 0x44;
    set_pm(&s, 10);
    wait_for_clock_near(&mut s, 97, 3000 + LOOK_MS, "headers: 0x44 was not accepted");
}

#[test]
fn manual_mode_ignores_pm25() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    assert_eq!(s.host_set(2, 5, "3"), 0, "manual: mode refused");
    assert_eq!(s.host_set(2, 4, "1"), 0, "manual: level refused");
    wait_for_clock_near(&mut s, 192, 3000, "manual: manual speed not reached");
    set_pm(&s, 300);
    clock_stays(&mut s, 192, 2500, "manual: PM changed manual speed");
}

#[test]
fn s1_holds_at_any_pm_level_and_under_a_sensor_flood() {
    let Some(mut s) = prepare_link() else { return };
    set_pm(&s, 300);
    wait_for_clock_near(&mut s, 475, 3000 + BOOT_EXTRA_MS, "S1 PM: initial speed not reached");
    s.b.pms.borrow_mut().period_ms = 32;
    let pressed = s.now_us();
    s.b.set_door(true);
    s.run_ms(50);
    assert_eq!(s.clock(), 0, "S1 PM: door did not stop clock within 50 ms");
    let elapsed = s.b.fan.borrow().last_stop_us - pressed;
    assert!(elapsed <= 50_000, "S1 PM: door stop exceeded 50 ms");
    set_pm(&s, 10);
    clock_stays(&mut s, 0, 1000, "S1 PM: clock ran with door open");
    set_pm(&s, 217);
    clock_stays(&mut s, 0, 1000, "S1 PM: clock ran with door open");
}

/// The speeds of the original for each PM2.5, up and down, with an empty
/// memory and with one that has another second limit and other speeds. Where ours differs
/// on purpose its speed is the third value.
#[test]
fn auto_steps_are_those_of_the_original() {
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
                let mut s = prepare_link()?;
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
                set_pm(&s, steps[0].0);
                s.establish();
                s.host_set(2, 2, "true");
                s.host_set(2, 5, "0");
                for (pm, original, ours) in steps {
                    set_pm(&s, pm);
                    s.host_run(12_500);
                    if !near(s.clock(), ours) {
                        return Some(format!("{name} memory, at {pm}: {} Hz, wanted {ours}, the original {original}", s.clock()));
                    }
                }
                None
            })
        });
        runs.into_iter().filter_map(|run| run.join().unwrap()).collect()
    });
    assert!(wrong.is_empty(), "steps: {wrong:?}");
}

#[test]
fn sensor_silence_raises_and_clears_the_pm_sensor_fault() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    wait_for_air(&mut s, 54, 2500, "pm-fault: initial reading missing");
    let m: u32 = s.host_get(91, 3).parse().unwrap();
    assert_eq!(m & 4, 0, "pm-fault: fault set with the sensor flowing");
    s.host_run(1200);
    let m: u32 = s.host_get(91, 3).parse().unwrap();
    assert_eq!(m & 4, 0, "pm-fault: fault with sensor flowing");
    s.b.pms.borrow_mut().enabled = false;
    wait_for_mask_bit(&mut s, 4, 4, 7500, "pm-fault: raised fault missing from 91:3");
    s.b.pms.borrow_mut().enabled = true;
    wait_for_mask_bit(&mut s, 4, 0, 3500, "pm-fault: fault not cleared in 91:3");
}

/// A header-0x43 sensor (Cubic PM2008MZ) is asked for its identity, which
/// stops its stream until the 1 s SET pulse (bench, DRIVER_PMS.md); the
/// serial number reaches 91:13 and the stream comes back.
#[test]
fn a_header_0x43_sensor_is_identified_and_streams_again() {
    let Some(mut s) = prepare_link() else { return };
    s.b.pms.borrow_mut().header = 0x43;
    s.establish();
    s.host_run(4000);
    let sent: Vec<u8> = s.b.serial[6].iter().map(|b| b.1).collect();
    assert_eq!(sent, [0x11, 0x01, 0x1E, 0xD0, 0x11, 0x01, 0x1F, 0xCF, 0x11, 0x01, 0x07, 0xE7], "identity: unexpected requests");
    assert!(s.log_contains("pm: sensor b\"PM V3.01.1.01\", serial [0, 1, 2, 3, 4], calibration Some(115)"), "{:?}", s.log());
    assert_eq!(s.host_get(91, 13), "\"00000001000200030004\"");
    let frames = s.b.pms.borrow().frames_sent;
    s.host_run(3000);
    assert!(s.b.pms.borrow().frames_sent >= frames + 2, "identity: the stream did not come back after the SET pulse");
    // With the coefficient read (1.15) the value is reported with it
    // divided out: 300 * 100 / 115 = 260 (DRIVER_PMS.md).
    s.b.pms.borrow_mut().pm25 = 300;
    s.host_wait_value(3, 6, "260", 2500, 200).expect("identity: readings did not resume");
}

/// Plugging in another sensor while running: the serial number and the
/// calibration of the old one go, and a header-0x43 sensor that comes later is
/// identified too.
#[test]
fn a_sensor_swapped_while_running_is_noticed() {
    let Some(mut s) = prepare_link() else { return };
    let swap = |s: &Sim, header: u8| s.b.pms.borrow_mut().header = header;
    let serial_bit = |s: &mut Sim| s.host_get(91, 2).parse::<u32>().unwrap() >> 4 & 1;
    swap(&s, 0x43);
    set_pm(&s, 300);
    s.establish();
    s.host_wait_value(3, 6, "260", 9000, 200).expect("swap: the first sensor was not calibrated");
    assert_eq!(s.host_get(91, 13), "\"00000001000200030004\"");
    assert_eq!(serial_bit(&mut s), 1);
    assert_eq!(s.host_get(91, 14), "\"H43\"");
    swap(&s, 0x44);
    s.host_run(5000);
    assert_eq!(s.host_get(3, 6), "300", "swap: the old calibration stayed");
    assert_eq!(s.host_get(91, 13), "-4004", "swap: the old serial number stayed");
    assert_eq!(serial_bit(&mut s), 0);
    assert_eq!(s.host_get(91, 14), "\"H44\"");
    let requests = s.b.pms.borrow().requests;
    swap(&s, 0x43);
    s.host_wait_value(3, 6, "260", 9000, 200).expect("swap: the sensor was not identified again");
    assert_eq!(s.host_get(91, 13), "\"00000001000200030004\"");
    s.host_run(10_000);
    assert_eq!(s.b.pms.borrow().requests, requests + 3, "swap: identified once");
}
