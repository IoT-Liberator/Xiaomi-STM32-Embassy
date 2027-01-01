//! Measure timer waveforms and rotor feedback independently. A GET reports
//! the last complete integration window, not the command at the time of GET.
use super::{ask, boot, indexed, power_on, press, reply, run, sleep_hz, start, ProductBoard};
use cortexsim_core::soc::{Wave, WaveEvent};
use firmware_scenarios::devices::{Device, Io};
use std::cell::RefCell;
use std::rc::Rc;

// Timer pin and period on the wire. Retain the period in ps, before the
// simulator rounds to Hz, to catch one-tick compare or reload errors.
struct Clock {
    pin: (u8, u8),
    period_ps: u64,
    high_ps: u64,
}

impl Device for Clock {
    fn wave(&mut self, _: &Io, e: &WaveEvent) {
        if (e.port, e.pin) == self.pin {
            (self.period_ps, self.high_ps) = match e.wave {
                Wave::Periodic {
                    period_ps, high_ps, ..
                } => (period_ps, high_ps),
                Wave::Level(_) => (0, 0),
            };
        }
    }
}

fn probe(b: &mut ProductBoard) -> Rc<RefCell<Clock>> {
    let clock = Rc::new(RefCell::new(Clock {
        pin: if indexed(b.product.id) {
            (0, 4)
        } else {
            (1, 0)
        },
        period_ps: 0,
        high_ps: 0,
    }));
    b.devices.push(clock.clone());
    clock
}

fn favorite(id: &str) -> (u8, u16, u16) {
    if indexed(id) {
        (11, 0, 14)
    } else {
        (3, 300, 2200)
    }
}

profile_tests!(favorite_periods);
fn favorite_periods(id: &str) {
    // All indexed positions and direct settings spanning rounding boundaries.
    let points: &[(u16, u64)] = if indexed(id) {
        &[
            (0, 9524),
            (1, 7692),
            (2, 6452),
            (3, 5556),
            (4, 4878),
            (5, 4348),
            (6, 3937),
            (7, 3584),
            (8, 3279),
            (9, 3040),
            (10, 2817),
            (11, 2639),
            (12, 2469),
            (13, 2232),
            (14, 2110),
        ]
    } else {
        &[
            (300, 13333),
            (388, 10309),
            (400, 10000),
            (850, 4717),
            (1222, 3279),
            (1279, 3135),
            (1600, 2500),
            (2000, 2000),
            (2200, 1818),
        ]
    };
    let mut b = boot(id);
    let clock = probe(&mut b);
    let (prop, _, _) = favorite(id);
    ask(
        &mut b,
        "set_properties 2 4 2 2 1 true",
        "result 2 4 0 2 1 0",
    );
    for &(level, period) in points {
        ask(
            &mut b,
            &format!("set_properties 9 {prop} {level}"),
            &format!("result 9 {prop} 0"),
        );
        run(&mut b, 550);
        let wire = clock.borrow();
        assert_eq!(
            wire.period_ps,
            period * 1_000_000,
            "Favorite timer period at {level}"
        );
        assert_eq!(
            wire.high_ps,
            period / 2 * 1_000_000,
            "Favorite duty at {level}"
        );
        assert_eq!(b.fan.borrow().run_episodes, 1);
    }
    ask(&mut b, "set_properties 2 1 false", "result 2 1 0");
    assert_eq!(clock.borrow().period_ps, 0);
}

profile_tests!(favorite_range);
fn favorite_range(id: &str) {
    let mut b = boot(id);
    let (prop, min, max) = favorite(id);
    let status = if indexed(id) { -4005 } else { -4003 };
    ask(
        &mut b,
        &format!("set_properties 9 {prop} {max} 2 4 2 2 1 true"),
        &format!("result 9 {prop} 0 2 4 0 2 1 0"),
    );
    let limit = if indexed(id) { 474 } else { 550 };
    for value in [i32::from(min) - 1, i32::from(max) + 1] {
        ask(
            &mut b,
            &format!("set_properties 9 {prop} {value}"),
            &format!("result 9 {prop} {status}"),
        );
        ask(
            &mut b,
            &format!("get_properties 9 {prop}"),
            &format!("result 9 {prop} 0 {max}"),
        );
        assert_eq!(
            b.fan.borrow().clock_hz(),
            limit,
            "invalid setting changed drive"
        );
    }
}

profile_tests!(feedback_window);
fn feedback_window(id: &str) {
    let mut b = boot(id);
    // Independent 150 pulses/s source on a 97 or 105 Hz command. The first
    // partial window is allowed to pass before observing the exact scale.
    {
        let mut f = b.fan.borrow_mut();
        f.params.tau_up_ms = 0.;
        let period_us = if indexed(id) { 9524. } else { 10309. };
        f.params.fg_per_clock = 150. * period_us / 1e6;
    }
    ask(
        &mut b,
        "set_properties 2 4 1 2 1 true",
        "result 2 4 0 2 1 0",
    );
    run(&mut b, 1500);
    let before = b.fan.borrow().fg_pulses;
    run(&mut b, 1000);
    assert_eq!(b.fan.borrow().fg_pulses - before, 150);
    assert_eq!(
        reply(&mut b, "get_properties 9 1"),
        "result 9 1 0 600",
        "incorrect tachometer scale"
    );
    assert_eq!(b.fan.borrow().clock_hz(), sleep_hz(id));
}

profile_tests!(coast_down);
fn coast_down(id: &str) {
    let mut b = boot(id);
    ask(
        &mut b,
        "set_properties 2 4 2 2 1 true",
        "result 2 4 0 2 1 0",
    );
    run(&mut b, 3000);
    let rpm = |b: &mut ProductBoard| {
        reply(b, "get_properties 9 1")
            .strip_prefix("result 9 1 0 ")
            .unwrap()
            .parse::<u16>()
            .unwrap()
    };
    let running = rpm(&mut b);
    assert!(running > 1000);
    b.set_guard(true);
    run(&mut b, 2);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    let pulses = b.fan.borrow().fg_pulses;
    run(&mut b, 2300);
    assert!(b.fan.borrow().fg_pulses > pulses);
    let coasting = rpm(&mut b);
    assert!(
        coasting > 0 && coasting < running,
        "{coasting} after stop from {running}"
    );
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(sleep_ignores_heavy_dust);
fn sleep_ignores_heavy_dust(id: &str) {
    let mut b = boot(id);
    ask(
        &mut b,
        "set_properties 2 4 1 2 1 true",
        "result 2 4 0 2 1 0",
    );
    {
        let mut p = b.pms.borrow_mut();
        p.header = 0x44;
        p.pm25 = 240;
        p.pm10 = 500;
        p.words[9] = 1;
    }
    run(&mut b, 2500);
    ask(
        &mut b,
        "get_properties 3 4 91 15",
        "result 3 4 0 240 91 15 0 100",
    );
    assert_eq!(b.fan.borrow().clock_hz(), sleep_hz(id));
    ask(&mut b, "set_properties 2 4 0", "result 2 4 0");
    run(&mut b, 1500);
    assert!(b.fan.borrow().clock_hz() > sleep_hz(id));
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(auto_without_samples);
fn auto_without_samples(id: &str) {
    let mut b = start(id);
    let _peer = super::sensor_peer(&mut b, id);
    run(&mut b, 3000);
    power_on(&mut b);
    run(&mut b, 2700);
    ask(
        &mut b,
        "get_properties 3 4 91 3",
        "result 3 4 -4004 91 3 0 36",
    );
    assert_eq!(b.fan.borrow().clock_hz(), sleep_hz(id));
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(contact_during_boot);
fn contact_during_boot(id: &str) {
    let mut b = start(id);
    b.set_guard(true);
    b.host
        .queue
        .push_back("down set_properties 2 1 true".into());
    run(&mut b, 3600);
    assert!(b
        .host
        .results
        .iter()
        .any(|(_, line)| line == "result 2 1 0"));
    b.set_guard(false);
    run(&mut b, 300);
    assert_eq!(
        b.fan.borrow().run_episodes,
        0,
        "start remembered across open contact"
    );
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    power_on(&mut b);
}

profile_tests!(contact_in_each_mode);
fn contact_in_each_mode(id: &str) {
    let mut b = boot(id);
    for mode in [2, 1, 0] {
        ask(
            &mut b,
            &format!("set_properties 2 4 {mode} 2 1 true"),
            "result 2 4 0 2 1 0",
        );
        run(&mut b, 150);
        assert!(b.fan.borrow().clock_hz() > 0);
        let edges = b.fan.borrow().run_episodes;
        b.set_guard(true);
        run(&mut b, 2);
        assert_eq!(
            b.fan.borrow().clock_hz(),
            0,
            "drive continued on open contact"
        );
        b.set_guard(false);
        run(&mut b, 150);
        assert_eq!(b.fan.borrow().run_episodes, edges);
        ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    }
}

profile_tests!(stall_at_startup);
fn stall_at_startup(id: &str) {
    let mut b = start(id);
    b.fan.borrow_mut().set_stalled(b.now_ps(), true);
    run(&mut b, 200);
    press(&mut b, 0, 150);
    let started = b.fan.borrow().last_start_us;
    assert_ne!(started, 0);
    run(&mut b, 5800);
    assert!(b.fan.borrow().clock_hz() > 0, "premature stall latch");
    run(&mut b, 200);
    let elapsed = b.fan.borrow().last_stop_us - started;
    assert!(
        (5_999_000..=6_003_000).contains(&elapsed),
        "stall cutoff {elapsed} us"
    );
    assert_eq!(b.fan.borrow().fg_pulses, 0);
    ask(
        &mut b,
        "get_properties 2 1 91 3",
        "result 2 1 0 false 91 3 0 34",
    );
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(feedback_before_deadline);
fn feedback_before_deadline(id: &str) {
    let mut b = start(id);
    b.fan.borrow_mut().set_stalled(b.now_ps(), true);
    run(&mut b, 200);
    press(&mut b, 0, 150);
    run(&mut b, 5100);
    b.fan.borrow_mut().set_stalled(b.now_ps(), false);
    run(&mut b, 1600);
    assert!(b.fan.borrow().fg_pulses > 0);
    assert_eq!(b.fan.borrow().run_episodes, 1);
    assert!(b.fan.borrow().clock_hz() > 0);
    ask(
        &mut b,
        "get_properties 2 1 91 3",
        "result 2 1 0 true 91 3 0 32",
    );
}

profile_tests!(stop_cancels_stall_timer);
fn stop_cancels_stall_timer(id: &str) {
    let mut b = start(id);
    b.fan.borrow_mut().set_stalled(b.now_ps(), true);
    run(&mut b, 200);
    press(&mut b, 0, 150);
    run(&mut b, 4100);
    ask(&mut b, "set_properties 2 1 false", "result 2 1 0");
    run(&mut b, 2200);
    ask(&mut b, "get_properties 91 3", "result 91 3 0 32");
    b.fan.borrow_mut().set_stalled(b.now_ps(), false);
    power_on(&mut b);
    assert_eq!(b.fan.borrow().run_episodes, 2);
}

profile_tests!(contact_during_uart_flood);
fn contact_during_uart_flood(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    b.pms.borrow_mut().period_ms = 40;
    run(&mut b, 1100);
    let frames = b.pms.borrow().frames_sent;
    run(&mut b, 210);
    assert!(
        b.pms.borrow().frames_sent >= frames + 4,
        "missing particle traffic"
    );
    let before_burst = b.host.lines.len();
    let burst = format!("down get_properties{}", " 3 4".repeat(32));
    b.host.queue.push_back(burst.clone());
    for _ in 0..50 {
        run(&mut b, 20);
        if b.host.sent.last().is_some_and(|(_, sent)| sent == &burst) {
            break;
        }
    }
    assert_eq!(b.host.sent.last().unwrap().1, burst);
    run(&mut b, 3);
    let opened = b.mcu.ns() / 1000;
    b.set_guard(true);
    run(&mut b, 2);
    b.set_guard(false);
    run(&mut b, 18);
    let stop = b
        .fan
        .borrow()
        .last_stop_us
        .checked_sub(opened)
        .expect("no new stop");
    eprintln!("UART flood {id} contact_stop_us={stop}");
    assert!(stop <= 20_000, "late contact stop under UART load");
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    run(&mut b, 850);
    let before_power_query = b.host.lines.len();
    ask(&mut b, "get_properties 2 1", "result 2 1 0 false");
    assert_eq!(
        b.fan.borrow().run_episodes,
        1,
        "short contact did not cancel power"
    );
    // A dropped request also leaves time to stop. Require the complete
    // reply for the 74 µg/m³ fixture before the separate power query.
    let expected = format!("result{}", " 3 4 0 74".repeat(32));
    assert_eq!(
        firmware_scenarios::command_reply(&b.host.lines[before_burst..before_power_query]),
        Some(expected.as_str()),
        "missing or incomplete 32-property reply under UART load"
    );
}
