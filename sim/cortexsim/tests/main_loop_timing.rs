//! Motor scheduling and deadline on Elite, 4, 4 Pro and Smartmi.
//! See `supervisor_deadline.rs` for the 3H.

mod harness;

use harness::any_board::{MiioLink, Unit};

#[test]
fn the_motor_preempts_a_hung_main_task_until_the_watchdog_resets_the_unit() {
    let mut u = Unit::running();
    u.hang();
    u.run(200);
    assert!(u.clock() > 0 && u.resets() == 0, "{}: motor did not preempt the hang", u.id);
    u.run(3500);
    assert_eq!(u.resets(), 1, "{}: watchdog failed to reset", u.id);
}

/// While the main task is hung it cannot withdraw the speed posted before
/// the opening. The motor executor must keep it off independently.
#[test]
fn closing_a_contact_cannot_restart_a_hung_unit() {
    let mut u = Unit::running();
    let id = u.id;
    let charge: &[(u8, u8)] = match id {
        "meb1" => &[(2, 11), (1, 3)],
        "mb5" | "vb4" => &[(2, 13)],
        _ => &[],
    };
    u.hang();
    u.one_of_four().set_guard(true);
    u.run(20);
    assert_eq!(u.clock(), 0, "{id}: did not stop at an open door");
    let runs = u.one_of_four().fan.borrow().run_episodes;
    u.one_of_four().set_guard(false);
    // Past the 50 ms close qualification and the 500 ms speed limiter.
    for elapsed in 1..=110 {
        u.run(10);
        let b = u.one_of_four();
        assert_eq!(b.fan.borrow().run_episodes, runs, "{id}: restarted within {} ms", elapsed * 10);
        for &(port, pin) in charge {
            assert!(!b.mcu.sys.p.f4.level(port, pin), "{id}: air treatment resumed");
        }
    }
    assert_eq!(u.resets(), 0, "{id}: reset before the watchdog");
}

/// Once the control task has switched off, a fresh power command works.
#[test]
fn the_contact_stop_allows_a_new_start_after_the_unit_switches_off() {
    let mut u = Unit::running();
    u.one_of_four().set_guard(true);
    u.run(20);
    u.one_of_four().set_guard(false);
    u.run(1100);
    assert_eq!(u.clock(), 0, "{}: restarted on closure", u.id);
    let (s, p) = u.ids().power;
    assert_eq!(u.get(s, p), "false");
    u.change(s, p, "true");
    u.run(1100);
    assert!(u.clock() > 0, "{}: fresh start blocked", u.id);
}

/// (deadline, fan, fan channel enable, trigger select + gated mode).
fn route(id: &str) -> (u32, u32, u32, u32) {
    const TIM2: u32 = 0x4000_0000;
    const TIM3: u32 = 0x4000_0400;
    const TIM4: u32 = 0x4000_0800;
    match id {
        "meb1" => (TIM4, TIM3, 0x10, 0x35),
        "mb5" | "za1" => (TIM4, TIM2, 0x10, 0x35),
        "vb4" => (TIM3, TIM4, 0x100, 0x25),
        _ => unreachable!(),
    }
}

#[test]
fn masked_interrupts_leave_only_the_gate_to_stop_the_clock() {
    let mut u = Unit::running();
    let (deadline, fan, channel, trigger) = route(u.id);
    let sys = u.one_of_four().mcu.sys.clone();
    let read = |at| sys.p.probe_read(&sys, at, 4);
    assert_eq!(read(fan + 8) & 0x77, trigger, "fan timer is not gated");
    assert_eq!(read(deadline) & 9, 9);
    assert_eq!(read(deadline + 4) & 0x70, 0x10);
    assert_eq!(read(deadline + 0x28), if u.id == "za1" { 1199 } else { 719 });
    assert_eq!(read(deadline + 0x2c), 1999);
    assert_eq!(read(deadline + 0x34), 499);

    sys.watch_writes(Some((deadline + 0x24, deadline + 0x28)));
    u.run(50);
    u.hang();
    u.one_of_four().mcu.cpu.regs.primask = 1;
    u.run(21);
    assert_eq!(u.clock(), 0, "clock continued while interrupts were masked");
    assert_eq!(u.resets(), 0);
    assert_eq!(read(deadline) & 1, 0);
    assert_eq!(read(fan) & 1, 1, "software stopped the timer");
    assert_ne!(read(fan + 0x20) & channel, 0, "software disabled the fan channel");
    let last = sys.take_watched_writes().last().expect("motor feed").0;
    let feed_us = sys.p.f4.clocks.borrow().ns(last) / 1000;
    let stop_us = u.one_of_four().fan.borrow().last_stop_us;
    assert!((19_900..=20_100).contains(&(stop_us - feed_us)), "stop at {stop_us} us, last feed at {feed_us} us");
}

#[test]
fn the_deadline_preempts_a_stalled_critical_section() {
    let mut u = Unit::running();
    // Only the deadline handler may run while a critical section is held.
    let deadline = if u.id == "vb4" { 29 } else { 30 };
    let lines = if u.id == "meb1" { 97 } else { 60 };
    let sys = u.one_of_four().mcu.sys.clone();
    for line in 0..lines {
        let priorities = sys.p.probe_read(&sys, 0xE000_E400 + (line & !3), 4);
        let priority = priorities >> ((line % 4) * 8) & 0xFF;
        assert_eq!(priority < 0x10, line == deadline, "{}: IRQ {line}, priority {priority:#x}", u.id);
    }
    u.hang();
    u.one_of_four().mcu.cpu.regs.basepri = 0x10;
    u.run(30);
    assert_eq!(u.resets(), 1, "deadline did not preempt BASEPRI");
    assert_eq!(u.clock(), 0);
}

#[test]
fn the_motor_executor_is_preempted_if_it_stalls() {
    let mut u = Unit::running();
    let at = u.endless_loop();
    let level = 16 + if u.id == "meb1" { 84 } else { 51 };
    u.go_to_from(level, at);
    assert_eq!(u.one_of_four().mcu.cpu.ipsr & 0x1ff, level);
    u.run(30);
    assert_eq!(u.resets(), 1, "deadline did not preempt the motor task");
    assert_eq!(u.clock(), 0);
}

/// Time between main task passes and supervisor feeds, including a busy host,
/// moving contacts and buses with absent peripherals.
#[test]
fn the_supervisor_keeps_its_deadline_under_load() {
    let mut longest = (0.0, 0.0);
    for what in ["start", "running", "busy host", "doors", "no storage, tag or climate sensor", "no tag"] {
        let results = std::thread::scope(|scope| {
            // Pass: the main loop notes its first step. Step: the deadline's count restarts.
            [false, true].map(|steps| scope.spawn(move || gaps(what, steps))).map(|t| t.join().unwrap())
        });
        let [pass, step] = results;
        eprintln!("{what}: pass {pass:.3} ms, step {step:.3} ms");
        longest = (pass.max(longest.0), step.max(longest.1));
    }
    assert!(longest.1 < 20.0, "a step of {:.0} ms", longest.1);
}

/// The longest time in ms between two writes.
fn gaps(what: &str, steps: bool) -> f64 {
    let mut u = Unit::fresh();
    let at = match (steps, u.id) {
        (true, "vb4") => 0x4000_0424,
        (true, _) => 0x4000_0824,
        (false, "meb1") => 0x4000_2868,
        (false, _) => 0x4000_6C1C,
    };
    let b = u.one_of_four();
    if what.starts_with("no storage") {
        b.mcu.sys.p.f4.i2c_devs.borrow_mut().iter_mut().for_each(Vec::clear);
    }
    if what == "no tag" {
        b.rfid.as_ref().unwrap().borrow_mut().tag = None;
    }
    let from_start = what == "start" || what.starts_with("no ");
    if !from_start {
        u.run(8000);
    }
    let b = u.one_of_four();
    b.mcu.sys.watch_writes(Some((at, at + 4)));
    let mut log = vec![];
    let (s, p, v) = u.favorite_run()[0];
    for n in 0..120 {
        let b = u.one_of_four();
        match what {
            "busy host" => {
                b.host.queue.push_back(format!("down set_properties {}", ["5 1 true", "6 1 true", "8 1 false", "2 4 2"][n % 4]));
                b.host.queue.push_back("down get_properties 2 1 2 2 3 1 3 4 3 6 3 7 3 8 4 1 4 3 91 1 91 3 91 5".into());
            }
            "doors" => b.set_guard(n % 8 < 3),
            _ => {}
        }
        if n % 10 == 5 {
            b.host.queue.push_back(format!("down set_properties {s} {p} {v}"));
        }
        u.run(100);
        let b = u.one_of_four();
        log.extend(b.mcu.sys.take_watched_writes());
    }
    assert_eq!(u.resets(), 0, "{} {what}: a reset", u.id);
    let b = u.one_of_four();
    let clocks = b.mcu.sys.p.f4.clocks.borrow();
    let times: Vec<f64> = log.iter().filter(|w| w.1 == at && (steps || w.2 & 0xFF == 1)).map(|w| clocks.ns(w.0) as f64 / 1e6).collect();
    assert!(times.len() > 100, "{what}: only {} writes", times.len());
    times.windows(2).map(|w| w[1] - w[0]).fold(0.0, f64::max)
}
