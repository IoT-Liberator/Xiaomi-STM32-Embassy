//! The MIIO link with a host standing in for the ESP32: identity, the probe of
//! service 91, requests, a host that falls silent, and garbage on the line.

use crate::harness::{
    image::slot_with_host,
    profile::{hz, FIRST_START_MS},
    sim::{MiioLink, SlotSim},
};
use crate::harness::{
    is_version,
    unit::{both, Unit},
};

fn assert_clock_stays_zero(s: &mut SlotSim, ms: u64) {
    for _ in (0..ms).step_by(10) {
        s.run(10);
        assert_eq!(s.clock(), 0, "the clock running with door open");
    }
}

pub fn the_probe_arms_service_91() {
    let mut s = Unit::startup();
    s.establish();
    let since = s.now_ms();
    s.run(1000);
    let reports = s
        .host()
        .lines_since(&format!("{} 91", crate::harness::miio::REPORT), since);
    assert!(!reports.is_empty(), "no service 91 report after the probe");
    let version = s.get(91, 5);
    assert!(is_version(&version), "91:5 spelling {version}");
}

pub fn a_command_cannot_exceed_the_levels_the_rate_limit_or_the_door() {
    let mut s = slot_with_host();
    s.establish();
    assert_eq!(s.set(2, 5, "3"), 0, "manual mode refused");
    assert_eq!(s.set(2, 4, "3"), 0, "level 3 refused");
    // The first start waits for the EEPROM read-out.
    s.wait_for_clock(hz::MANUAL[2], FIRST_START_MS)
        .expect("the clock did not reach level 3");
    s.wait_value(2, 4, "3", 1000, 200).unwrap();
    assert_eq!(s.set(2, 4, "9"), -4005, "expected -4005 for level 9");
    let clock = s.clock();
    assert_eq!(
        clock,
        hz::MANUAL[2],
        "the clock changed after invalid level"
    );
    // Requests arrive once per poll: alternate levels 1 and 3 for three
    // seconds and count the clock steps.
    s.b.opts.host_step_ms = 10;
    let mut times = vec![];
    let mut previous = clock;
    for tick in 0..150u64 {
        if tick % 5 == 0 {
            let level = if (tick / 5) % 2 == 0 { 1 } else { 3 };
            s.b.host
                .queue
                .push_back(format!("down set_properties 2 4 {level}"));
        }
        s.run(20);
        let c = s.clock();
        if c != previous {
            times.push(tick * 20);
        }
        previous = c;
    }
    let max_changes = (0..3000)
        .step_by(20)
        .map(|start| {
            times
                .iter()
                .filter(|&&t| start <= t && t < start + 1000)
                .count()
        })
        .max()
        .unwrap_or(0);
    assert!(
        times.len() >= 3,
        "the command burst changed the clock only {} times; the rate-limit check would be vacuous",
        times.len()
    );
    assert!(max_changes <= 2, "rate limit exceeded");
    s.b.set_door(true);
    s.wait_for_clock(0, 50)
        .expect("the clock did not reach expected value");
    s.b.host
        .queue
        .push_back("down set_properties 2 2 true".into());
    s.b.host.queue.push_back("down set_properties 2 4 3".into());
    assert_clock_stays_zero(&mut s, 500);
}

/// A fixed speed makes an unexpected change observable even while the air varies.
fn online() -> Unit {
    let mut u = Unit::new(Default::default());
    if u.id == "mb3" {
        u.change(2, 5, "3");
        u.change(2, 4, "3");
    } else {
        for (s, p, v) in u.favorite_run() {
            u.change(s, p, v);
        }
    }
    u.run(FIRST_START_MS);
    assert!(u.clock() > 0);
    if u.id == "mb3" {
        assert_eq!(u.clock(), hz::MANUAL[2]);
    }
    u
}

/// Only the 3H retains the request across a brief interruption.
fn check_after_pulse(u: &mut Unit, before: u32) {
    u.run(1050);
    assert_eq!(
        u.clock(),
        if u.id == "mb3" { before } else { 0 },
        "clock after closing"
    );
}

pub fn host_loss_keeps_the_fan_running_and_the_interlock_alive() {
    let mut u = online();
    let clock = u.clock();
    u.host().silent = true;
    let since = u.now_ms();
    u.run(9000);
    let before = both!(u, b => b.fan.borrow().fg_pulses);
    u.run(1000);
    let after = both!(u, b => b.fan.borrow().fg_pulses);
    assert_eq!(u.clock(), clock, "the clock after host loss");
    assert!(after > before, "tach pulses stopped after host loss");
    assert!(u
        .host()
        .lines_since(
            &format!("{} 91", crate::harness::miio::REPORT),
            since + 3500
        )
        .is_empty());
    u.door(true);
    u.run(50);
    assert_eq!(u.clock(), 0, "door failed to stop the clock");
    u.door(false);
    check_after_pulse(&mut u, clock);
    u.host().silent = false;
    assert_eq!(u.get(91, 1), "1", "no response when the host returns");
}

fn send(u: &mut Unit, bytes: &[u8]) {
    // The host connects to USART1, except on 4 Pro (UART4) and Smartmi (USART2).
    let (port, base) = match u.id {
        "vb4" => (4, 0x4000_4c00),
        "za1" => (2, 0x4000_4400),
        _ => (1, 0x4001_1000),
    };
    both!(u, b => {
        let sys = &b.mcu.sys;
        sys.p.f4.uart_rx.borrow_mut()[port].extend(bytes);
        sys.p.rx_byte(sys, base, 0);
    });
}

/// Interrupt a running fan halfway through the same burst in both cases.
fn noisy_opening(u: &mut Unit, clock: u32, pulse: bool) {
    // Fixed noise fixture, MT19937 with seed 0x5133.
    let data = include_bytes!("../data/link-garbage-5133.bin");
    assert_eq!(data.len(), 3000);
    both!(u, b => b.opts.host_step_ms = 0);
    let mut pressed = 0;
    let (chunks, rest) = data.as_chunks::<10>();
    assert!(rest.is_empty());
    for (i, chunk) in chunks.iter().enumerate() {
        if i == 150 {
            assert_eq!(u.clock(), clock, "stopped before the opening");
            pressed = both!(u, b => b.mcu.ns() / 1000);
            u.door(true);
        }
        if pulse && i == 200 {
            assert_eq!(u.clock(), 0, "pulse failed to stop the fan");
            u.door(false);
        }
        send(u, chunk);
        u.run(1);
    }
    let stopped = both!(u, b => b.fan.borrow().last_stop_us);
    assert!(
        (pressed..=pressed + 50_000).contains(&stopped),
        "reaction under link garbage exceeded 50 ms"
    );
    if !pulse {
        for _ in 0..20 {
            u.run(10);
            assert_eq!(u.clock(), 0, "clock running with the door open");
        }
    }
    // One CR ends whatever line the flood left open.
    send(u, b"\r");
    both!(u, b => b.opts.host_step_ms = 20);
    u.establish();
}

pub fn a_short_door_pulse_under_link_noise_preserves_the_contact_policy() {
    let mut u = online();
    let clock = u.clock();
    noisy_opening(&mut u, clock, true);
    check_after_pulse(&mut u, clock);
}

pub fn an_open_door_stops_the_fan_under_garbage_on_the_link() {
    let mut u = online();
    let clock = u.clock();
    noisy_opening(&mut u, clock, false);
    u.door(false);
    for _ in 0..105 {
        u.run(10);
        assert_eq!(
            u.clock(),
            0,
            "closing the door revived the cancelled request"
        );
    }
    let power = u.ids().power;
    assert_eq!(u.get(power.0, power.1), "false");
    u.on();
    assert_eq!(
        u.clock(),
        clock,
        "fresh ON did not restore the requested speed"
    );
}

/// All transfer products support Favorite, including Smartmi without Manual.
/// Queue commands faster than the motor can accept new nonzero speeds.
pub fn a_speed_burst_obeys_the_motor_change_interval() {
    for extended in [false, true] {
        let mut u = Unit::running();
        if extended {
            u.establish();
        }
        check_speed_burst(u, extended);
    }
}

fn check_speed_burst(mut u: Unit, extended: bool) {
    let (siid, piid) = u.ids().favorite;
    let mut previous = u.clock();
    let mut changes = vec![];
    let before = u.host().results.len();
    for tick in 0..150 {
        if tick % 5 == 0 {
            let level = if tick % 10 == 0 { 1 } else { 9 };
            u.host()
                .queue
                .push_back(format!("down set_properties {siid} {piid} {level}"));
        }
        u.run(20);
        let speed = u.clock();
        if speed != previous && speed != 0 {
            changes.push(tick * 20);
            previous = speed;
        }
    }
    // Factory Smartmi uses 400 ms polls plus a 100 ms result slot.
    // The negotiated link must still overdrive the 500 ms motor limit.
    let factory_smartmi = !extended && u.id == "za1";
    let replies = &u.host().results[before..];
    if factory_smartmi {
        assert_eq!(replies.len(), 6, "factory command cadence");
    } else {
        assert!(replies.len() > 6, "only {} commands", replies.len());
    }
    assert!(
        replies
            .iter()
            .all(|(_, r)| r.split_whitespace().nth(3) == Some("0")),
        "{replies:?}"
    );
    assert!(changes.len() >= 3, "too few changes: {changes:?}");
    assert!(
        changes.windows(2).all(|p| p[1] - p[0] >= 500),
        "{changes:?}"
    );
    u.door(true);
    u.run(10);
    assert_eq!(u.clock(), 0, "stops must bypass the limit");
}
