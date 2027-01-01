//! Motor scheduling and hardware deadlines on the OLED assemblies.
//! safety.rs covers stalls on all targets. supervisor_deadline.rs traces TIM4 gating TIM5.

mod harness;

use harness::unit::{both, MiioLink, Unit};

/// While the main task is hung it cannot withdraw the speed posted before
/// the opening. The motor executor must keep it off independently.
#[test]
fn closing_a_contact_cannot_restart_a_hung_unit() {
    let mut u = Unit::running();
    let id = u.id;
    let charge = u.expected().air_treatment_pins;
    u.hang();
    u.door(true);
    u.run(20);
    assert_eq!(u.clock(), 0, "{id}: did not stop at an open door");
    // A motor stop is immediate even on a board whose wire contract waits
    // for a sustained opening before cancelling the power request.
    u.run(open_confirmation_ms(id) - 20);
    let runs = both!(u, b => b.fan.borrow().run_episodes);
    u.door(false);
    // Past the 50 ms close qualification and the 500 ms speed limiter.
    for elapsed in 1..=110 {
        u.run(10);
        assert_eq!(
            both!(u, b => b.fan.borrow().run_episodes),
            runs,
            "{id}: restarted within {} ms",
            elapsed * 10
        );
        for &(port, pin) in charge {
            assert!(
                !both!(u, b => b.mcu.sys.p.f4.level(port, pin)),
                "{id}: air treatment resumed"
            );
        }
    }
    assert_eq!(u.resets(), 0, "{id}: reset before the watchdog");
}

/// Once the control task has switched off, a fresh power command works.
#[test]
fn the_contact_stop_allows_a_new_start_after_the_unit_switches_off() {
    let mut u = Unit::running();
    u.door(true);
    u.run(20);
    assert_eq!(u.clock(), 0, "did not inhibit drive at an open door");
    u.run(open_confirmation_ms(u.id) - 20);
    u.door(false);
    u.run(1100);
    assert_eq!(u.clock(), 0, "{}: restarted on closure", u.id);
    let (s, p) = u.ids().power;
    assert_eq!(u.get(s, p), "false");
    u.change(s, p, "true");
    u.run(1100);
    assert!(u.clock() > 0, "{}: fresh start blocked", u.id);
}

// Independent fixtures for cancellation semantics. Link tests also check
// that a brief 3H opening may resume without cancelling the request.
fn open_confirmation_ms(id: &str) -> u64 {
    match id {
        "mb3" => 300,
        _ => 20,
    }
}

/// (deadline, fan, fan channel enable, trigger select + gated mode).
fn route(id: &str) -> (u32, u32, u32, u32) {
    const TIM2: u32 = 0x4000_0000;
    const TIM3: u32 = 0x4000_0400;
    const TIM4: u32 = 0x4000_0800;
    match id {
        "mb3" => (TIM4, 0x4000_0c00, 0x10, 0x25),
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
    let sys = both!(u, b => b.mcu.sys.clone());
    let read = |at| sys.p.probe_read(&sys, at, 4);
    assert_eq!(read(fan + 8) & 0x77, trigger, "fan timer is not gated");
    assert_eq!(read(deadline) & 9, 9);
    assert_eq!(read(deadline + 4) & 0x70, 0x10);
    assert_eq!(
        read(deadline + 0x28),
        match u.id {
            "mb3" => firmware_scenarios::clock_trial::selected().mhz * 10 - 1,
            "za1" => 1199,
            _ => 719,
        }
    );
    assert_eq!(read(deadline + 0x2c), 1999);
    assert_eq!(read(deadline + 0x34), 499);

    sys.watch_writes(Some((deadline + 0x24, deadline + 0x28)));
    u.run(50);
    u.hang();
    both!(u, b => b.mcu.cpu.regs.primask = 1);
    u.run(21);
    assert_eq!(u.clock(), 0, "clock continued while interrupts were masked");
    assert_eq!(u.resets(), 0);
    assert_eq!(read(deadline) & 1, 0);
    assert_eq!(read(fan) & 1, 1, "software stopped the timer");
    assert_ne!(
        read(fan + 0x20) & channel,
        0,
        "software disabled the fan channel"
    );
    let last = sys.take_watched_writes().last().expect("motor feed").0;
    let feed_us = sys.p.f4.clocks.borrow().ns(last) / 1000;
    let stop_us = both!(u, b => b.fan.borrow().last_stop_us);
    assert!(
        (19_900..=20_100).contains(&(stop_us - feed_us)),
        "stop at {stop_us} us, last feed at {feed_us} us"
    );
}

#[test]
fn the_deadline_preempts_a_stalled_critical_section() {
    let mut u = Unit::running();
    // Only the deadline handler may run while a critical section is held.
    let deadline = if u.id == "vb4" { 29 } else { 30 };
    let lines = if matches!(u.id, "mb3" | "meb1") {
        97
    } else {
        60
    };
    let sys = both!(u, b => b.mcu.sys.clone());
    for line in 0..lines {
        let priorities = sys.p.probe_read(&sys, 0xE000_E400 + (line & !3), 4);
        let priority = priorities >> ((line % 4) * 8) & 0xFF;
        assert_eq!(
            priority < 0x10,
            line == deadline,
            "{}: IRQ {line}, priority {priority:#x}",
            u.id
        );
    }
    u.hang();
    both!(u, b => b.mcu.cpu.regs.basepri = 0x10);
    u.run(30);
    assert_eq!(u.resets(), 1, "deadline did not preempt BASEPRI");
    assert_eq!(u.clock(), 0);
}
