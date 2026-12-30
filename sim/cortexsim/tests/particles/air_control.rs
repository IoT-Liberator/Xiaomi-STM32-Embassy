//! Exercise the motor clock as well as the radio reading. Transfer targets
//! expose RPM in 91:30. The calibrated slot uses whole hertz on that wire.

use crate::harness::{
    gas::Gas,
    unit::{both, MiioLink, Setup, Unit},
};

fn powered(header: u8, raw: u16) -> Unit {
    let mut u = Unit::silent(Setup {
        sensor: Some(header),
        ..Default::default()
    });
    Gas::steady_if_fitted(&mut u);
    both!(u, b => {
        let mut p = b.pms.borrow_mut();
        p.pm25 = raw;
        p.words[0] = 0;
        p.words[9] = 0;
    });
    u.run(3500);
    assert_eq!(u.get(91, 1), "1");
    u.on();
    u
}

fn clock_reaches(u: &mut Unit, rpm: i32, within_ms: u64) {
    let scale = u.expected().speed_per_hz;
    for _ in 0..within_ms / 50 {
        if (u.clock() * scale).abs_diff(rpm as u32) <= scale {
            return;
        }
        u.run(50);
    }
    panic!(
        "expected 91:30 target {rpm} within {within_ms} ms, got {} Hz",
        u.clock()
    );
}

pub fn auto_uses_the_corrected_pm25_on_startup() {
    let mut u = powered(0x42, 63);
    let (s, p) = u.ids().pm25;
    assert_eq!(u.get(s, p), "39");
    // 39 is one fifth of the distance from the anchors at 35 and 55.
    let (_, speeds) = u.anchors();
    let corrected = speeds[2] + (speeds[3] - speeds[2] + 2) / 5;
    let curve = u.get(91, 30);
    assert_eq!(
        curve
            .trim_matches('"')
            .split(',')
            .nth(14)
            .unwrap()
            .parse::<i32>()
            .unwrap(),
        corrected,
        "used raw particles instead of corrected mass"
    );
    clock_reaches(&mut u, corrected, 20_000);
    assert_eq!(u.resets(), 0);
}

/// Once the last good sample expires a stream of bad frames must not
/// keep the fan high. A new complete sample must restore Auto.
pub fn corrupt_frames_expire_and_valid_frames_restore_the_motor() {
    let mut u = powered(0x44, 180);
    let (s, p) = u.ids().pm25;
    let (_, speeds) = u.anchors();
    clock_reaches(&mut u, speeds[5], 20_000);
    let sensor = u.transfer().pms.clone();
    let before = sensor.borrow().frames_sent;
    sensor.borrow_mut().corrupt_checksum = true;
    u.run(2500);
    assert_eq!(u.get(s, p), "180", "expired a good reading too early");
    u.run(4000);
    assert!(sensor.borrow().frames_sent > before + 2);
    assert_eq!(u.get(s, p), "-4004", "bad frames refreshed data");
    // A missing radio value alone cannot prove that Auto released the
    // old PM sample. Check demand before the independent ramp settles.
    let curve = u.get(91, 30);
    assert_eq!(
        curve
            .trim_matches('"')
            .split(',')
            .nth(14)
            .and_then(|v| v.parse::<i32>().ok()),
        Some(speeds[0]),
        "expired particles still drive Auto"
    );
    clock_reaches(&mut u, speeds[0], 37_000);
    sensor.borrow_mut().corrupt_checksum = false;
    u.run(2500);
    assert_eq!(u.get(s, p), "180");
    clock_reaches(&mut u, speeds[5], 20_000);
    assert_eq!(u.resets(), 0);
}

pub fn sensor_silence_raises_and_clears_the_pm_sensor_fault() {
    let mut u = powered(0x44, 38);
    let sensor = u.transfer().pms.clone();
    let fault = |u: &mut Unit| u.get(91, 3).parse::<u32>().unwrap() & 4;
    let (s, p) = u.ids().pm25;
    assert_eq!(u.get(s, p), "38");
    assert_eq!(fault(&mut u), 0);
    sensor.borrow_mut().enabled = false;
    u.run(2500);
    assert_eq!(fault(&mut u), 0, "sensor fault before expiry");
    u.run(15_000);
    assert_eq!(fault(&mut u), 4, "missing particle fault");
    assert_eq!(u.get(s, p), "-4004");
    sensor.borrow_mut().pm25 = 12;
    sensor.borrow_mut().enabled = true;
    u.run(3000);
    assert_eq!(u.get(s, p), "12");
    assert_eq!(fault(&mut u), 0, "fault after fresh measurement");
    assert_eq!(u.resets(), 0);
}

fn air_does_not_change_requested_speed(u: &mut Unit) {
    let speed = u.clock();
    assert!(speed > 0);
    let (s, p) = u.ids().pm25;
    for (pm25, index) in [(180, 90), (5, 1)] {
        {
            let mut sensor = u.transfer().pms.borrow_mut();
            sensor.pm25 = pm25;
            sensor.words[0] = index;
        }
        for _ in 0..50 {
            u.run(50);
            assert_eq!(u.clock(), speed, "a fixed speed followed the air");
        }
        assert_eq!(u.get(s, p), pm25.to_string());
        assert_eq!(u.get(91, 15), index.to_string());
    }
    assert_eq!(u.resets(), 0);
}

pub fn favorite_keeps_its_speed_while_air_reports_change() {
    let mut u = powered(0x44, 40);
    for (s, p, value) in u.favorite_run() {
        u.change(s, p, value);
    }
    u.run(1500);
    let (s, p) = u.ids().mode;
    assert_eq!(u.get(s, p), "2");
    air_does_not_change_requested_speed(&mut u);
}

pub fn manual_mode_ignores_pm25() {
    let mut u = powered(0x44, 40);
    let (s, p) = u.ids().mode;
    u.change(s, p, "3");
    u.change(2, 5, "1");
    u.run(1500);
    assert_eq!(u.get(s, p), "3");
    assert_eq!(u.get(2, 5), "1");
    air_does_not_change_requested_speed(&mut u);
}

/// Match the same H44 reading before and after the brightness command.
/// A stream fault still expires PM and drops Auto to minimum while dark.
pub fn a_dark_panel_keeps_the_sensor_live_and_detects_a_lost_stream() {
    let mut u = powered(0x44, 180);
    let (_, speeds) = u.anchors();
    let ids = u.ids();
    let (s, p) = ids.pm25;
    let fault = |u: &mut Unit| u.get(91, 3).parse::<u32>().unwrap() & 4;
    clock_reaches(&mut u, speeds[5], 20_000);
    u.change(ids.light.0, ids.light.1, u.brightness_levels()[2]);
    u.run(5000);
    assert!(!u.panel_lit());
    let sensor = both!(u, b => b.pms.clone());
    let before = sensor.borrow().frames_sent;
    u.run(10_000);
    assert!(
        sensor.borrow().frames_sent >= before + 8,
        "sensor stopped with the display"
    );
    assert_eq!(u.get(s, p), "180");
    assert_eq!(fault(&mut u), 0);
    sensor.borrow_mut().enabled = false;
    u.run(2500);
    assert_eq!(u.get(s, p), "180");
    u.run(14_000);
    assert_eq!(u.get(s, p), "-4004");
    assert_eq!(fault(&mut u), 4, "dark UI hid a missing sensor");
    // A missing radio value alone cannot prove that Auto released the
    // old PM sample. Check demand before the independent ramp settles.
    let curve = u.get(91, 30);
    assert_eq!(
        curve
            .trim_matches('"')
            .split(',')
            .nth(14)
            .and_then(|v| v.parse::<i32>().ok()),
        Some(speeds[0]),
        "expired particles still drive Auto"
    );
    clock_reaches(&mut u, speeds[0], 37_000);
    sensor.borrow_mut().enabled = true;
    u.run(3500);
    assert_eq!(u.get(s, p), "180");
    assert_eq!(fault(&mut u), 0);
    clock_reaches(&mut u, speeds[5], 20_000);
    assert_eq!(u.resets(), 0);
}
