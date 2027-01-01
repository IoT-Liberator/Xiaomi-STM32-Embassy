//! The 3H's particle sensor on USART6: its parser, the reading at 3:6, the Auto curve
//! and the fault at 91:3 bit 2.

use crate::harness::{
    image::slot_with_host,
    sim::{MiioLink, Sim},
};

fn wait_for_air(s: &mut Sim, value: u32, limit: u64, failure: &str) {
    match s.wait_value(3, 6, &value.to_string(), limit, 200) {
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
        s.run(50);
        t += 50;
        let c = s.clock();
        let ok = if expected == 0 {
            c == 0
        } else {
            near(c, expected)
        };
        assert!(ok, "{failure} (clock {c})");
    }
}

fn wait_for_clock_near(s: &mut Sim, expected: u32, max_ms: u64, failure: &str) -> u64 {
    let mut t = 0;
    while t < max_ms {
        s.run(10);
        t += 10;
        if near(s.clock(), expected) {
            return t;
        }
    }
    panic!("{failure} (clock {})", s.clock());
}

fn wait_for_mask_bit(s: &mut Sim, bit: u32, expected: u32, limit: u64, failure: &str) {
    let t0 = s.now_ms();
    while s.now_ms() - t0 < limit {
        let m: u32 = s.get(91, 3).parse().unwrap();
        if m & bit == expected {
            eprintln!("91:3 bit {bit} = {expected} after {} ms", s.now_ms() - t0);
            return;
        }
        s.run(100);
    }
    panic!("{failure}");
}

// The first motor start is ~2.4 s after boot (EEPROM read-out at
// 100 kHz and the boot logo, CortexSim's docs/SCENARIO_TIMING.md); waits that span it get 2 s more.
const BOOT_EXTRA_MS: u64 = 2000;
// Curve ticks move through the full speed span in 17.6 s up or 35.2 s down.
const RAMP_UP_MS: u64 = 20_000;
const RAMP_DOWN_MS: u64 = 37_000;

pub fn pm_reading_reaches_air_telemetry() {
    let mut s = slot_with_host();
    s.establish();
    wait_for_air(&mut s, 54, 2500, "initial Air reading missing");
    s.b.set_pm25(63);
    wait_for_air(&mut s, 39, 2500, "PM 39 missing");
}

pub fn header_0x42_readings_are_corrected_over_the_whole_range() {
    let mut s = slot_with_host();
    s.establish();
    s.b.set_pm25(2300);
    wait_for_air(&mut s, 999, 2500, "raw 2300 not reported as 999");
    s.b.set_pm25(300);
    wait_for_air(&mut s, 215, 2500, "raw 300 not reported as 215");
    s.b.set_pm25(20000);
    wait_for_air(&mut s, 999, 2500, "raw 20000 not capped at 999");
    s.b.set_pm25(1);
    wait_for_air(&mut s, 1, 2500, "raw 1 not reported as 1");
    s.b.pms.borrow_mut().header = 0x43;
    s.b.set_pm25(300);
    wait_for_air(&mut s, 300, 2500, "header 0x43 was corrected");
}

pub fn auto_uses_the_corrected_pm25_on_startup() {
    let mut s = slot_with_host();
    // H42 sends 63 and the calibrated reading is 39. At 39 the common
    // curve is one fifth of the way from 1363 to 1506 RPM.
    s.b.set_pm25(63);
    s.establish();
    wait_for_air(&mut s, 39, 2500, "missing corrected reading");
    wait_for_clock_near(&mut s, 347, RAMP_UP_MS, "Auto did not use corrected PM2.5");
}

pub fn corrupt_frames_are_ignored() {
    let mut s = slot_with_host();
    s.establish();
    s.b.set_pm25(0);
    wait_for_clock_near(&mut s, 97, 3000, "initial speed not reached");
    let since = s.now_ms();
    s.b.pms.borrow_mut().corrupt_checksum = true;
    s.b.set_pm25(300);
    // The bad frames still arrive after the previous valid sample expires.
    for _ in 0..13_000 / 50 {
        s.run(50);
        assert!(
            s.clock().abs_diff(97) <= 1,
            "clock changed on corrupt frames"
        );
    }
    assert!(
        !s.b.host
            .values_since(3, 6, since)
            .contains(&"215".to_string()),
        "corrupt PM appeared in 3:6"
    );
    s.b.pms.borrow_mut().corrupt_checksum = false;
    wait_for_air(&mut s, 215, 2500, "valid reading did not recover");
    wait_for_clock_near(&mut s, 537, RAMP_UP_MS, "Auto did not recover");
}

pub fn sensor_silence_falls_back_to_the_no_reading_speed() {
    let mut s = slot_with_host();
    s.establish();
    s.b.set_pm25(300);
    wait_for_clock_near(&mut s, 537, RAMP_UP_MS, "initial speed not reached");
    s.b.pms.borrow_mut().enabled = false;
    for _ in 0..7 {
        clock_stays(&mut s, 537, 500, "reading expired too early");
    }
    s.wait_value(3, 6, "-4004", 3000, 100)
        .expect("3:6 still has a value");
    // Expiration must change the motor command promptly. The motor reaches
    // the fallback gradually under the current down-ramp policy.
    let expired = s.now_ms();
    while s.now_ms() - expired < 3000 && s.clock().abs_diff(537) <= 1 {
        s.run(50);
    }
    assert!(s.clock() < 536, "motor did not ramp down after expiry");
    let remaining = RAMP_DOWN_MS.saturating_sub(s.now_ms() - expired);
    wait_for_clock_near(&mut s, 97, remaining, "no-reading speed not reached");
    s.b.pms.borrow_mut().enabled = true;
    wait_for_clock_near(&mut s, 537, RAMP_UP_MS, "sensor did not recover");
}

pub fn parser_resynchronises_after_garbage_and_a_truncated_frame() {
    let mut s = slot_with_host();
    s.b.set_pm25(63);
    s.establish();
    wait_for_air(&mut s, 39, 2500, "initial reading missing");
    let now = s.b.now_ps();
    s.b.pms.borrow_mut().send_garbage(now, 7);
    s.b.pms.borrow_mut().send_truncated(now, 20);
    s.b.pms.borrow_mut().header = 0x44;
    s.b.set_pm25(200);
    wait_for_air(&mut s, 200, 3500, "did not resynchronise");
}

pub fn all_three_header_kinds_are_accepted() {
    let mut s = slot_with_host();
    s.b.set_pm25(63);
    s.establish();
    wait_for_air(&mut s, 39, 2500, "0x42 was not accepted");
    s.b.pms.borrow_mut().header = 0x43;
    wait_for_air(&mut s, 54, 9000, "0x43 was not accepted and calibrated");
    s.b.pms.borrow_mut().header = 0x44;
    wait_for_air(&mut s, 63, 2500, "0x44 was not accepted");
}

pub fn auto_responds_to_clean_h42_after_corrupted_input() {
    let mut s = slot_with_host();
    s.b.set_pm25(10);
    s.establish();
    wait_for_air(&mut s, 6, 2500, "initial H42 sample missing");
    // Start from a stable positive clock so the subsequent acceleration
    // cannot be the delayed initial startup ramp.
    s.run(RAMP_UP_MS);
    let initial = s.clock();
    assert!(initial > 0);
    clock_stays(&mut s, initial, 500, "unstable initial clock");
    let now = s.b.now_ps();
    s.b.pms.borrow_mut().send_garbage(now, 7);
    s.b.pms.borrow_mut().send_truncated(now, 20);
    s.b.set_pm25(217);
    s.run(3500);
    assert!(
        s.clock() > initial + 1,
        "Auto did not accelerate after H42 resynchronisation"
    );
}

pub fn auto_responds_to_h43_and_h44_measurements() {
    let mut s = slot_with_host();
    s.b.set_pm25(1);
    s.establish();
    wait_for_air(&mut s, 1, 2500, "initial H42 sample missing");
    wait_for_clock_near(
        &mut s,
        97,
        BOOT_EXTRA_MS + 3000,
        "initial Auto clock missing",
    );
    s.b.pms.borrow_mut().header = 0x43;
    s.b.set_pm25(80);
    wait_for_air(&mut s, 69, 9000, "calibrated H43 sample missing");
    s.run(RAMP_UP_MS);
    let h43 = s.clock();
    assert!(h43 > 98, "H43 did not accelerate Auto");
    clock_stays(&mut s, h43, 500, "unstable H43 clock");
    s.b.pms.borrow_mut().header = 0x44;
    s.b.set_pm25(10);
    wait_for_air(&mut s, 10, 2500, "H44 sample missing");
    s.run(3000);
    assert!(s.clock() + 1 < h43, "H44 did not decelerate Auto");
}

pub fn manual_mode_ignores_pm25() {
    let mut s = slot_with_host();
    s.establish();
    assert_eq!(s.set(2, 5, "3"), 0, "mode refused");
    assert_eq!(s.set(2, 4, "1"), 0, "level refused");
    wait_for_clock_near(&mut s, 192, 3000, "manual speed not reached");
    s.b.set_pm25(300);
    clock_stays(&mut s, 192, 2500, "PM changed manual speed");
}

pub fn an_open_door_stops_the_fan_under_a_flood_of_sensor_frames() {
    let mut s = slot_with_host();
    s.b.set_pm25(300);
    wait_for_clock_near(
        &mut s,
        537,
        RAMP_UP_MS + BOOT_EXTRA_MS,
        "initial speed not reached",
    );
    s.b.pms.borrow_mut().period_ms = 32;
    let pressed = s.now_us();
    s.b.set_guard(true);
    s.run(50);
    assert_eq!(s.clock(), 0, "door did not stop clock within 50 ms");
    let elapsed = s.b.fan.borrow().last_stop_us - pressed;
    assert!(elapsed <= 50_000, "door stop exceeded 50 ms");
    s.b.set_pm25(10);
    clock_stays(&mut s, 0, 1000, "clock ran with door open");
    s.b.set_pm25(217);
    clock_stays(&mut s, 0, 1000, "clock ran with door open");
}

pub fn sensor_silence_raises_and_clears_the_pm_sensor_fault() {
    let mut s = slot_with_host();
    s.establish();
    wait_for_air(&mut s, 54, 2500, "initial reading missing");
    let m: u32 = s.get(91, 3).parse().unwrap();
    assert_eq!(m & 4, 0, "fault set with the sensor flowing");
    s.run(1200);
    let m: u32 = s.get(91, 3).parse().unwrap();
    assert_eq!(m & 4, 0, "fault with sensor flowing");
    s.b.pms.borrow_mut().enabled = false;
    wait_for_mask_bit(&mut s, 4, 4, 7500, "raised fault missing from 91:3");
    s.b.pms.borrow_mut().enabled = true;
    wait_for_mask_bit(&mut s, 4, 0, 3500, "fault not cleared in 91:3");
}

/// Observe the electrical interval independently of driver timestamps
/// and of the simulated sensor's decision to resume its stream.
#[derive(Default)]
struct RecoveryLine {
    falling_ps: Option<u64>,
    pulses_ps: Vec<u64>,
}

impl firmware_scenarios::devices::Device for RecoveryLine {
    fn pin(&mut self, io: &firmware_scenarios::devices::Io, e: &cortexsim_core::soc::PinEvent) {
        if (e.port, e.pin) == (0, 15) {
            if !e.level {
                self.falling_ps = Some(io.ps(e.cycle));
            } else if let Some(start) = self.falling_ps.take() {
                self.pulses_ps.push(io.ps(e.cycle) - start);
            }
        }
    }
}

/// A header-0x43 sensor (Cubic PM2008MZ) is asked for its identity, which
/// stops its stream until the 1 s SET pulse (bench, docs/drivers/sensors/particles.md); the
/// serial number reaches 91:13 and the stream comes back.
pub fn a_header_0x43_sensor_is_identified_and_streams_again() {
    let mut s = slot_with_host();
    let line = std::rc::Rc::new(std::cell::RefCell::new(RecoveryLine::default()));
    s.b.devices.push(line.clone());
    s.b.pms.borrow_mut().header = 0x43;
    s.establish();
    s.run(4000);
    let sent: Vec<u8> = s.b.serial[6].iter().map(|b| b.1).collect();
    assert_eq!(
        sent,
        crate::particle_uart::DIALOGUE.concat(),
        "unexpected requests"
    );
    assert!(
        !s.log_contains("serial [0, 1, 2, 3, 4]"),
        "sensor serial leaked to the log"
    );
    assert!(
        !s.log_contains("00000001000200030004"),
        "sensor serial leaked to the log"
    );
    assert_eq!(s.get(91, 13), "\"00000001000200030004\"");
    let frames = s.b.pms.borrow().frames_sent;
    s.run(3000);
    let duration = line
        .borrow()
        .pulses_ps
        .iter()
        .copied()
        .max()
        .expect("PA15 pulse");
    eprintln!("SET recovery low {} us", duration / 1_000_000);
    assert!(
        duration >= 1_000_000_000_000,
        "short recovery pulse: {duration} ps"
    );
    assert!(
        s.b.pms.borrow().frames_sent >= frames + 2,
        "the stream did not come back after the SET pulse"
    );
    // With the coefficient read (1.15) the value is reported with it
    // divided out: 300 * 100 / 115 = 260 (docs/drivers/sensors/particles.md).
    s.b.set_pm25(300);
    s.wait_value(3, 6, "260", 2500, 200)
        .expect("readings did not resume");
}

/// Plugging in another sensor while running: the serial number and the
/// calibration of the old one go, and a header-0x43 sensor that comes later is
/// identified too.
pub fn a_sensor_swapped_while_running_is_noticed() {
    let mut s = slot_with_host();
    let swap = |s: &Sim, header: u8| s.b.pms.borrow_mut().header = header;
    let serial_bit = |s: &mut Sim| s.get(91, 2).parse::<u32>().unwrap() >> 4 & 1;
    swap(&s, 0x43);
    s.b.set_pm25(300);
    s.establish();
    s.wait_value(3, 6, "260", 9000, 200)
        .expect("the first sensor was not calibrated");
    assert_eq!(s.get(91, 13), "\"00000001000200030004\"");
    assert_eq!(serial_bit(&mut s), 1);
    assert_eq!(s.get(91, 14), "\"H43\"");
    swap(&s, 0x44);
    s.run(5000);
    assert_eq!(s.get(3, 6), "300", "the old calibration stayed");
    assert_eq!(s.get(91, 13), "-4004", "the old serial number stayed");
    assert_eq!(serial_bit(&mut s), 0);
    assert_eq!(s.get(91, 14), "\"H44\"");
    let requests = s.b.pms.borrow().requests;
    swap(&s, 0x43);
    s.wait_value(3, 6, "260", 9000, 200)
        .expect("the sensor was not identified again");
    assert_eq!(s.get(91, 13), "\"00000001000200030004\"");
    s.run(10_000);
    assert_eq!(s.b.pms.borrow().requests, requests + 3, "identified once");
}
