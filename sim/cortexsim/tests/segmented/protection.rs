//! Exercise the packed application's stop paths. Timing comes from the
//! simulated MCU clock, independently of UART polling.
use super::{ask, power_on, reply, run, start};
use cortexsim_core::cpu::Memory;
use cortexsim_core::mcu::Stop;
use firmware_scenarios::assembly::AfterReset;
use firmware_scenarios::assembly::ProductBoard;

enum Failure {
    Fault,
    Starved,
    Masked,
}

fn exercise(id: &str) {
    for injection in [Failure::Fault, Failure::Starved, Failure::Masked] {
        let mut b = running(id);
        let mcu = &mut b.mcu;
        for i in 0..48 {
            let at = i * 4;
            assert_eq!(
                mcu.mem.read32(0x2000_0000 + at),
                mcu.mem.read32(0x0800_2000 + at),
                "vector {i} overwritten"
            );
        }
        assert_eq!(mcu.sys.p.soc.core.mem_mode.get(), 3);
        assert!(mcu.cpu.v6m);
        assert_eq!(mcu.cpu.ipsr, 0);
        let began = mcu.ns();
        // Exercise ARMv6-M exception entry through the real SRAM alias.
        // Leave the application bytes intact. The harness reserves the
        // loader area at 0x08000100 for an endless Thumb loop.
        if matches!(injection, Failure::Fault) {
            mcu.load(&0xde00u16.to_le_bytes(), 0x0800_0100); // UDF
        }
        mcu.cpu.regs.r[15] = 0x0800_0101;
        mcu.cpu.regs.primask = u32::from(matches!(injection, Failure::Masked));
        if matches!(injection, Failure::Fault) {
            b.run_until_ns(began + 1);
            assert_eq!(b.mcu.cpu.ipsr, 3);
            // The handler must reset the stack before entering Rust.
            b.mcu.cpu.regs.r[13] = 0x1fff_ffe0;
            b.mcu.cpu.regs.msp = 0x1fff_ffe0;
        }
        if !matches!(injection, Failure::Masked) {
            let window = if matches!(injection, Failure::Fault) {
                1
            } else {
                21
            };
            run(&mut b, window);
            assert_eq!(b.fan.borrow().clock_hz(), 0, "deadline did not stop drive");
            let elapsed = b
                .fan
                .borrow()
                .last_stop_us
                .checked_sub(began / 1000)
                .expect("no new stop edge");
            eprintln!("{id} {window} ms stop window, observed {elapsed} us");
            assert!(elapsed <= window * 1000);
            if matches!(injection, Failure::Starved) {
                assert!(elapsed >= 19_000);
            }
        }
        b.run_ms(350);
        assert_eq!(b.reset_log.len(), 1, "watchdog did not reset");
        assert_eq!(b.reset_log[0].1, "IWDG");
        assert!(b.mcu.sys.strict.errors.borrow().is_empty());
    }
}

fn running(id: &str) -> ProductBoard {
    let mut b = start(id);
    run(&mut b, 3600);
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    run(&mut b, 1000);
    assert!(b.fan.borrow().clock_hz() > 0);
    b
}

#[test]
fn mb4() {
    exercise("mb4")
}
#[test]
fn mb4a() {
    exercise("mb4a")
}
#[test]
fn rmb1() {
    exercise("rmb1")
}

profile_tests!(unexpected_external_irq);
fn unexpected_external_irq(id: &str) {
    // Software-pend the last slot of the modeled NVIC. This checks the
    // end of the SRAM table without assuming a physical peripheral on IRQ31.
    const ISER: u32 = 0xe000_e100;
    const ISPR: u32 = 0xe000_e200;
    const IRQ: u32 = 31;
    const BIT: u32 = 1 << IRQ;

    let mut b = start(id);
    let sys = b.mcu.sys.clone();
    let requested = |reg| sys.p.probe_read(&sys, reg, 4) & BIT;
    let inject = || {
        sys.p.probe_write(&sys, ISER, 4, BIT);
        sys.p.probe_write(&sys, ISPR, 4, BIT);
        assert_eq!(requested(ISER), BIT);
        assert_eq!(requested(ISPR), BIT);
    };

    // Synthetic handoff. The loader masks exceptions before the first
    // instruction. The application owns disabling and clearing old requests.
    b.mcu.cpu.regs.primask = 1;
    inject();
    run(&mut b, 3600);
    assert_eq!(requested(ISER), 0, "inherited IRQ still enabled");
    assert_eq!(requested(ISPR), 0, "inherited IRQ still pending");
    assert_eq!(b.fan.borrow().run_episodes, 0);
    power_on(&mut b);
    assert_eq!(b.mcu.cpu.regs.primask, 0);
    assert_eq!(b.mcu.cpu.ipsr, 0);
    assert_eq!(b.mcu.sys.p.soc.core.mem_mode.get(), 3);

    // Leave the foreground PC and masks alone. Observe the actual exception
    // before the shared stop handler can cut drive or the watchdog can reset.
    let starts = b.fan.borrow().run_episodes;
    let began = b.mcu.ns();
    inject();
    assert_eq!(b.run_until_ns(began + 1), Stop::Reached);
    assert_eq!(b.mcu.cpu.ipsr, 16 + IRQ, "external IRQ not taken");
    assert!(b.fan.borrow().clock_hz() > 0);
    run(&mut b, 1);
    assert_eq!(
        b.fan.borrow().clock_hz(),
        0,
        "external IRQ did not stop drive"
    );
    let elapsed = b
        .fan
        .borrow()
        .last_stop_us
        .checked_sub(began / 1000)
        .expect("no new stop edge");
    eprintln!("{id} IRQ{IRQ} stopped drive after {elapsed} us");
    assert!(elapsed <= 1000);

    b.opts.after_reset = AfterReset::Boot;
    b.set_key(0, true);
    assert_eq!(b.run_ms(350), Stop::Reached);
    assert_eq!(b.fan.borrow().run_episodes, starts, "restart during reset");
    retention::expect_local_restart(&mut b, "IWDG");
}

/// Enter the application after reset just as at initial startup. CortexSim
/// preserves SRAM and does not model this board's original loader.
mod retention {
    use super::*;

    // First word after the 48 remapped vectors and the 32-byte UART ring.
    const MOTOR_LATCH: u32 = 0x2000_00e0;

    pub(super) fn expect_local_restart(b: &mut ProductBoard, cause: &str) {
        assert_eq!(b.reset_log.len(), 1);
        assert_eq!(b.reset_log.pop().unwrap().1, cause);
        let starts = b.fan.borrow().run_episodes;
        run(b, 150);
        b.set_key(0, false);
        run(b, 3500);
        assert_eq!(b.fan.borrow().run_episodes, starts, "key held across reset");
        let reason = if cause == "IWDG" { 3 } else { 0 };
        ask(
            b,
            "get_properties 91 7",
            &format!(r#"result 91 7 0 "{reason},-,-""#),
        );
        ask(b, "set_properties 2 1 true", "result 2 1 0");
        run(b, 500);
        assert_eq!(
            reply(b, "get_properties 2 1"),
            "result 2 1 0 false",
            "remote restart after reset"
        );
        assert_eq!(
            b.fan.borrow().run_episodes,
            starts,
            "remote restart after reset"
        );
        b.set_key(0, true);
        run(b, 150);
        b.set_key(0, false);
        run(b, 500);
        assert_eq!(b.fan.borrow().run_episodes, starts + 1);
        assert!(b.fan.borrow().clock_hz() > 0);
    }

    fn exercise(id: &str) {
        let mut b = running(id);
        b.opts.after_reset = AfterReset::Boot;
        ask(&mut b, "get_properties 91 7", r#"result 91 7 0 "0,-,-""#);
        let healthy = b.mcu.mem.read32(MOTOR_LATCH);
        b.fan.borrow_mut().set_stalled(b.now_ps(), true);
        run(&mut b, 6500);
        assert_eq!(b.fan.borrow().clock_hz(), 0);
        let stalled = b.mcu.mem.read32(MOTOR_LATCH);
        assert_ne!(stalled, healthy);
        b.fan.borrow_mut().set_stalled(b.now_ps(), false);
        b.set_key(0, true);
        b.pin_reset();
        expect_local_restart(&mut b, "NRST");
        assert_eq!(b.mcu.mem.read32(MOTOR_LATCH), healthy);

        // A healthy rotor has no existing stall. Starve the polled loop
        // with interrupts masked. Only the independent watchdog can act.
        b.set_key(0, true);
        b.mcu.cpu.regs.r[15] = 0x0800_0101;
        b.mcu.cpu.regs.primask = 1;
        b.run_ms(350);
        expect_local_restart(&mut b, "IWDG");

        // A later pin reset must not replay a cleared watchdog flag or
        // restore a stall that a new local press already acknowledged.
        b.pin_reset();
        assert_eq!(b.reset_log.pop().unwrap().1, "NRST");
        run(&mut b, 3600);
        assert_eq!(b.fan.borrow().clock_hz(), 0);
        ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
        run(&mut b, 500);
        assert!(b.fan.borrow().clock_hz() > 0);

        // A torn warm record cannot count as a deliberate acknowledgement.
        b.pin_reset();
        b.mcu.mem.write32(MOTOR_LATCH, healthy ^ 1);
        expect_local_restart(&mut b, "NRST");

        // A true power-on ignores the stale SRAM record. It starts off
        // and accepts the first deliberate command without a key press.
        let mut cold = start(id);
        cold.mcu.mem.write32(MOTOR_LATCH, stalled);
        run(&mut cold, 3600);
        assert_eq!(cold.fan.borrow().run_episodes, 0);
        ask(&mut cold, "set_properties 2 1 true", "result 2 1 0");
        run(&mut cold, 500);
        assert!(cold.fan.borrow().clock_hz() > 0);
    }

    #[test]
    fn mb4() {
        exercise("mb4")
    }
    #[test]
    fn mb4a() {
        exercise("mb4a")
    }
    #[test]
    fn rmb1() {
        exercise("rmb1")
    }
}
