//! The 3H's MIIO link with a host standing in for the ESP32: identity, the probe of
//! service 91, requests, a host that falls silent, and garbage on the line.

mod harness;
use harness::{is_version, three_h::*};

fn assert_clock_stays_zero(s: &mut Sim, ms: u64) {
    for _ in (0..ms).step_by(10) {
        s.run(10);
        assert_eq!(s.clock(), 0, "commands: the clock running with door open");
    }
}

#[test]
fn the_firmware_names_its_model_and_leaves_service_91_out_before_the_probe() {
    let mut s = prepare_link();
    s.wait_line("get_down", 4000, 0).unwrap();
    let text = s.host_text(0);
    assert!(text.contains("model zhimi.airpurifier.mb3"), "miio: model line missing");
    assert!(!text.contains(" 91 "), "miio: service 91 before the probe");
}

#[test]
fn the_probe_arms_service_91() {
    let mut s = prepare_link();
    s.establish();
    let since = s.now_ms();
    s.run(1000);
    let reports = s.b.host.lines_since("properties_changed 91", since);
    assert!(!reports.is_empty(), "probe: no service 91 report after the probe");
    let version = s.get(91, 5);
    assert!(is_version(&version), "probe: 91:5 spelling {version}");
}

#[test]
fn a_command_cannot_exceed_the_levels_the_rate_limit_or_the_door() {
    let mut s = prepare_link();
    s.establish();
    assert_eq!(s.set(2, 5, "3"), 0, "commands: manual mode refused");
    assert_eq!(s.set(2, 4, "3"), 0, "commands: level 3 refused");
    // The first start waits for the EEPROM read-out.
    s.wait_for_clock(hz::MANUAL[2], FIRST_START_MS).expect("commands: the clock did not reach level 3");
    s.wait_value(2, 4, "3", 1000, 200).unwrap();
    assert_eq!(s.set(2, 4, "9"), -4005, "commands: expected -4005 for level 9");
    let clock = s.clock();
    assert_eq!(clock, hz::MANUAL[2], "commands: the clock changed after invalid level");
    // Requests arrive once per poll: alternate levels 1 and 3 for three
    // seconds and count the clock steps.
    s.b.opts.host_step_ms = 10;
    let mut times = vec![];
    let mut previous = clock;
    for tick in 0..150u64 {
        if tick % 5 == 0 {
            let level = if (tick / 5) % 2 == 0 { 1 } else { 3 };
            s.b.host.queue.push_back(format!("down set_properties 2 4 {level}"));
        }
        s.run(20);
        let c = s.clock();
        if c != previous {
            times.push(tick * 20);
        }
        previous = c;
    }
    let max_changes = (0..3000).step_by(20).map(|start| times.iter().filter(|&&t| start <= t && t < start + 1000).count()).max().unwrap_or(0);
    assert!(times.len() >= 3, "commands: the command burst changed the clock only {} times; the rate-limit check would be vacuous", times.len());
    assert!(max_changes <= 2, "commands: rate limit exceeded");
    s.b.set_door(true);
    s.wait_for_clock(0, 50).expect("the clock did not reach expected value");
    s.b.host.queue.push_back("down set_properties 2 2 true".into());
    s.b.host.queue.push_back("down set_properties 2 4 3".into());
    assert_clock_stays_zero(&mut s, 500);
}

#[test]
fn host_loss_keeps_the_fan_running_and_the_interlock_alive() {
    let mut s = prepare_link();
    s.establish();
    s.set(2, 5, "3");
    s.set(2, 4, "3");
    // The first start waits for the EEPROM read-out.
    s.wait_for_clock(hz::MANUAL[2], FIRST_START_MS).expect("the clock did not reach expected value");
    s.host_silent(true);
    let since = s.now_ms();
    s.run(9000);
    let before = s.pulses();
    s.run(1000);
    let after = s.pulses();
    assert_eq!(s.clock(), hz::MANUAL[2], "host loss: the clock after host loss");
    assert!(after > before, "host loss: tach pulses stopped after host loss");
    let reports = s.b.host.lines_since("properties_changed 91", since + 3500);
    assert!(reports.is_empty(), "host loss: service 91 still reported to a silent host");
    s.b.set_door(true);
    s.wait_for_clock(0, 50).expect("host loss: door failed to stop the clock");
    s.b.set_door(false);
    s.wait_for_clock(hz::MANUAL[2], 1050).expect("host loss: the clock failed to resume");
}

#[test]
fn an_open_door_stops_the_fan_under_garbage_on_the_link() {
    let mut s = prepare_link();
    // The first start waits for the EEPROM read-out.
    s.wait_for_clock(hz::AUTO, FIRST_START_MS).expect("the clock did not reach expected value");
    // random.Random(0x5133).randbytes(3000) in Python.
    let data = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/link-garbage-5133.bin")).unwrap();
    assert_eq!(data.len(), 3000);
    // Nobody reads the link while this is written.
    s.b.opts.host_step_ms = 0;
    let mut pressed = 0;
    for chunk in 0..300 {
        if chunk == 150 {
            pressed = s.now_us();
            s.b.set_door(true);
        }
        s.usart1_write(&data[chunk * 10..(chunk + 1) * 10]);
        s.run(1);
    }
    s.b.opts.host_step_ms = 20;
    assert_eq!(s.clock(), 0, "door: reaction under link garbage exceeded 50 ms");
    let stopped = s.b.fan.borrow().last_stop_us;
    let elapsed = stopped as i64 - pressed as i64;
    assert!((0..=50_000).contains(&elapsed), "door: reaction under link garbage exceeded 50 ms ({elapsed} us)");
    assert_clock_stays_zero(&mut s, 200);
    s.b.set_door(false);
    // One CR ends whatever line the flood left open.
    s.usart1_write(b"\r");
    s.establish();
    s.wait_for_clock(hz::AUTO, 1100).expect("the clock did not reach expected value");
}
