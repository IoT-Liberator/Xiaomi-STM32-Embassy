//! Contact and tach failures on the boards with a latched contact stop.
use crate::harness::unit::{Contact, MiioLink, Unit};

fn episodes(u: &mut Unit) -> u64 {
    u.transfer().fan.borrow().run_episodes
}

pub fn saved_power_cannot_start_the_fan_behind_an_open_contact() {
    let mut on = Unit::running();
    let stored = on.transfer().ee.borrow().memory.clone();
    for &contact in Contact::fitted() {
        let mut u = Unit::fresh();
        u.transfer().ee.borrow_mut().memory = stored.clone();
        contact.set(&mut u, true);
        u.run(8000);
        let power = u.ids().power;
        // The 4 and 4 Pro reject the command. Elite and Smartmi acknowledge
        // it, but the open contact still overrides the requested power.
        let code = if matches!(u.id, "mb5" | "vb4") { 1 } else { 0 };
        assert_eq!(u.set(power.0, power.1, "true"), code);
        u.run(1000);
        assert_eq!(u.get(power.0, power.1), "false");
        assert_eq!(episodes(&mut u), 0);
        contact.set(&mut u, false);
        u.run(1100);
        assert_eq!(episodes(&mut u), 0);
        assert_eq!(u.resets(), 0);
        u.on();
        assert!(u.clock() > 0);
    }
}

pub fn polling_stops_the_fan_even_without_the_contact_irq() {
    for &contact in Contact::fitted() {
        let mut u = Unit::running();
        // Elite door and 4 Pro lid use EXTI9_5. The 4 lid uses EXTI2.
        let irq = match (u.id, contact) {
            ("meb1", Contact::Door) | ("vb4", Contact::Lid) => 23,
            ("mb5", Contact::Lid) => 8,
            _ => 10,
        };
        let sys = u.transfer().mcu.sys.clone();
        let mask = 1 << irq;
        let enabled = || sys.p.probe_read(&sys, 0xe000_e100, 4) & mask;
        assert_eq!(enabled(), mask);
        sys.p.probe_write(&sys, 0xe000_e180, 4, mask);
        assert_eq!(enabled(), 0);
        let before = episodes(&mut u);
        // The motor task alone can see this opening. Thread mode cannot
        // write OFF to the EEPROM before the pin reset.
        u.hang();
        contact.set(&mut u, true);
        u.run(50);
        assert_eq!(u.clock(), 0, "poll did not stop the fan");
        assert_eq!(episodes(&mut u), before);
        assert_eq!(enabled(), 0);
        assert_eq!(sys.p.probe_read(&sys, 0xe000_e200, 4) & mask, mask, "no pending edge");
        assert_eq!(u.resets(), 0);
        contact.set(&mut u, false);
        u.transfer().pin_reset();
        u.run(8000);
        assert_eq!(episodes(&mut u), before, "polled opening lost at reset");
        let (s, p) = u.ids().power;
        assert_eq!(u.get(s, p), "false");
    }
}

fn stall(u: &mut Unit, stalled: bool) {
    let b = u.transfer();
    b.fan.borrow_mut().set_stalled(b.now_ps(), stalled);
}

/// A running fan past its 5 s spin-up grace, then a 2 s stall window.
/// Sample every 10 ms to distinguish the stop and the 10 s retry delay.
fn stopped() -> Unit {
    let mut u = Unit::running();
    u.run(6000);
    assert!(u.clock() > 0);
    stall(&mut u, true);
    for _ in 0..210 {
        u.run(10);
        if u.clock() == 0 {
            return u;
        }
    }
    panic!("stalled clock did not stop");
}

/// A speed change can briefly stop the hardware timer, so count retries at
/// the end of their ten-second backoff, not every timer reconfiguration.
fn retry(u: &mut Unit) {
    let before = episodes(u);
    u.run(9900);
    assert_eq!(episodes(u), before, "premature retry");
    for _ in 0..60 {
        u.run(10);
        if u.clock() > 0 {
            return;
        }
    }
    panic!("missing retry after backoff");
}

pub fn a_transient_stall_recovers_after_the_backoff() {
    let mut u = stopped();
    stall(&mut u, false);
    retry(&mut u);
    let feedback = u.transfer().fan.borrow().fg_pulses;
    for _ in 0..150 {
        u.run(100);
        assert!(u.clock() > 0, "stopped after the rotor recovered");
    }
    assert!(u.transfer().fan.borrow().fg_pulses > feedback);
    assert_eq!(u.resets(), 0);
}

pub fn a_persistent_stall_retries_twice_and_ignores_noise_when_latched() {
    let mut u = stopped();
    for _ in 0..2 {
        retry(&mut u);
        // Observe the next stop so the next ten-second interval starts there.
        for _ in 0..710 {
            u.run(10);
            if u.clock() == 0 {
                break;
            }
        }
        assert_eq!(u.clock(), 0, "retry continued without feedback");
    }
    let before = episodes(&mut u);
    assert_ne!(u.get(91, 3).parse::<u32>().unwrap() & 3, 0);
    stall(&mut u, false);
    let b = u.transfer();
    b.fan.borrow_mut().pulse_fg(b.now_ps(), 50);
    u.run(15_000);
    assert_eq!(episodes(&mut u), before, "unexpected third retry");
    assert_eq!(u.clock(), 0);
    assert_eq!(u.resets(), 0);
}

pub fn a_contact_opened_in_backoff_cancels_the_retry() {
    let mut u = stopped();
    let before = episodes(&mut u);
    u.door(true);
    u.run(11_000);
    u.door(false);
    u.run(1100);
    assert_eq!(episodes(&mut u), before);
    assert_eq!(u.clock(), 0);
    assert_eq!(u.resets(), 0);
}
