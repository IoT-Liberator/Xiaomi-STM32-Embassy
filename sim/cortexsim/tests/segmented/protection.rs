//! Test the exact packed transfer with the polling loop suspended. Timing
//! comes from the simulated MCU clock, independently of UART polling.
use super::{ask, run, start};
use cortexsim_core::cpu::Memory;
use cortexsim_purifier::product::ProductBoard;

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
        assert_eq!(mcu.sys.p.f4.f0.mem_mode.get(), 3);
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
            let elapsed = b.fan.borrow().last_stop_us.checked_sub(began / 1000).expect("no new stop edge");
            eprintln!("{id} {window} ms stop window, observed {elapsed} us");
            assert!(elapsed <= window * 1000);
            if matches!(injection, Failure::Starved) { assert!(elapsed >= 19_000); }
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
