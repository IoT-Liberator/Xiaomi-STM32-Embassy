//! Interrupt-driven touch controllers. The 3H has one pad on PC7.
//! Elite signals changes on PA10 and reports four pads in one status byte.
use crate::harness::{
    profile::hz,
    unit::{both, MiioLink, Slot, Transfer, Unit},
};

fn reads(u: &mut Unit) -> u64 {
    match &mut u.board {
        Slot(s) => s.b.touch.borrow().status_reads,
        Transfer(s) => s.b.touch.as_ref().unwrap().borrow().status_reads,
    }
}

/// Hold motor and door vectors pending at the NVIC while the touch vector
/// runs. A shared EXTI pending register must not make it own unrelated bits.
pub fn the_touch_interrupt_leaves_pending_motor_and_door_edges_armed() {
    const EXTI_IMR: u32 = 0x4001_3c00;
    const EXTI_PR: u32 = EXTI_IMR + 0x14;
    let mut u = Unit::startup();
    let (motor_lines, motor_irqs) = match &mut u.board {
        Slot(s) => {
            s.b.pms.borrow_mut().pm25 = 0;
            s.establish();
            s.wait_for_clock(hz::LOWEST, 4000).unwrap();
            (1 | (1 << 4), (1 << 6) | (1 << 10))
        }
        Transfer(_) => {
            u.establish();
            u.on();
            ((1 << 4) | (1 << 5), (1 << 10) | (1 << 23))
        }
    };
    u.run(1000);
    assert!(u.clock() > 0);
    let sys = both!(u, b => b.mcu.sys.clone());
    let lines = |reg| sys.p.probe_read(&sys, reg, 4) & motor_lines;
    sys.p.probe_write(&sys, 0xe000_e180, 4, motor_irqs);
    u.run(25);
    u.door(true);
    u.run(1);
    assert_eq!(lines(EXTI_PR), motor_lines);
    let before = reads(&mut u);
    match &mut u.board {
        Slot(s) => s.touch(true),
        Transfer(s) => s.b.set_touch(2),
    }
    u.run(25);
    assert!(reads(&mut u) > before, "touch not serviced");
    assert_eq!(lines(EXTI_IMR), motor_lines, "touch masked motor lines");
    assert_eq!(lines(EXTI_PR), motor_lines, "touch consumed motor edges");
    sys.p.probe_write(&sys, 0xe000_e100, 4, motor_irqs);
    u.run(5);
    assert_eq!(lines(EXTI_PR), 0, "pending interrupt not serviced");
    assert_eq!(u.resets(), 0);
}

/// Elite polls while a pad is held. A lost release interrupt must not leave
/// the key down, and the bus must go quiet again after release.
pub fn polls_only_a_held_pad_and_catches_a_missed_release() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.ids().mode;
    u.change(s, p, "0");
    let before = reads(&mut u);
    u.run(1000);
    assert_eq!(reads(&mut u), before, "polled at idle");
    u.press_mask(u.panel().mode);
    u.run(80);
    let first = reads(&mut u);
    assert!(first > before);
    u.run(120);
    assert!(reads(&mut u) > first, "held pad not sampled");
    let sys = u.transfer().mcu.sys.clone();
    const EXTI15_10: u32 = 1 << (40 - 32);
    sys.p.probe_write(&sys, 0xe000_e184, 4, EXTI15_10);
    assert_eq!(sys.p.probe_read(&sys, 0xe000_e104, 4) & EXTI15_10, 0);
    u.press_mask(0);
    u.run(500);
    assert_eq!(u.get(s, p), "1", "lost release became a hold");
    sys.p.probe_write(&sys, 0xe000_e104, 4, EXTI15_10);
    u.run(500);
    let after = reads(&mut u);
    u.run(1000);
    assert_eq!(reads(&mut u), after);
    assert_eq!(u.get(s, p), "1", "stale interrupt repeated the tap");
    assert_eq!(u.resets(), 0);
}

pub fn a_long_bus_outage_cancels_the_press_and_allows_the_next_tap() {
    let mut u = Unit::new(Default::default());
    u.on();
    let (s, p) = u.ids().mode;
    u.change(s, p, "0");
    let mode = u.panel().mode;
    u.press_mask(mode);
    u.run(100);
    let sys = u.transfer().mcu.sys.clone();
    let bus = u.buses()[1];
    let held = reads(&mut u);
    sys.p.f4.i2c_hold(&sys, bus, u32::MAX);
    u.run(800);
    u.press_mask(0);
    u.run(500);
    assert_eq!(reads(&mut u), held);
    assert!(u.clock() > 0);
    sys.p.f4.i2c_hold(&sys, bus, 0);
    u.run(1500);
    assert!(reads(&mut u) > held);
    assert_eq!(u.get(s, p), "0", "phantom tap after a lost sample");
    u.press_and_release(mode, 200);
    u.run(500);
    assert_eq!(u.get(s, p), "1");
    assert_eq!(u.resets(), 0);
}
