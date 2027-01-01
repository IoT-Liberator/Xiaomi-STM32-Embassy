//! Inject a panic, an invalid instruction, a stray interrupt or a hang into
//! the packed 3H image. The fault-stop and supervisor-deadline tests observe
//! the resulting shutdown.

use super::deadline_timer::Deadline;
use super::{
    image::slot_without_host,
    profile::{hz, FIRST_START_MS},
    sim::{MiioLink, SlotSim},
};

pub const DEMAND_HZ: u32 = hz::LOWEST;
pub const RECORD: u32 = 0x2003_FFF0;

pub fn prepare_fault() -> (SlotSim, Deadline) {
    let s = slot_without_host();
    let d = Deadline::watch(&s);
    (s, d)
}

/// The record of failed starts.
pub fn record(s: &SlotSim) -> u32 {
    s.read32(RECORD)
}

pub fn wait_for_fan_start(s: &mut SlotSim, failure: &str) {
    // The first start waits for the EEPROM read-out.
    if let Err(e) = s.wait_for_clock(DEMAND_HZ, FIRST_START_MS) {
        panic!("{failure}: {e}");
    }
}

pub fn start_healthy_fan(s: &mut SlotSim, failure: &str) {
    wait_for_fan_start(s, failure);
    s.run(300);
}

/// Wait for the supervisor to qualify the boot with the radio still absent.
pub fn wait_for_fault_healthy_mark(s: &mut SlotSim) {
    for _ in (0..5000).step_by(50) {
        if record(s) == 0xB07A_00FF {
            return;
        }
        s.run(50);
    }
    panic!("healthy mark missing");
}

#[derive(Clone, Copy)]
pub enum Fault {
    /// A panic in the main program.
    Panic,
    UndefinedInstruction,
    /// A request on a line without a handler.
    StrayInterrupt,
    /// A panic in the task that drives the motor.
    SupervisorPanic,
    /// That task never returns.
    SupervisorStall,
    /// Thread mode stops making progress outside a critical section.
    ThreadStall,
    /// The main program hangs with every interrupt masked.
    MaskedStall,
    /// It hangs inside a critical section.
    SectionStall,
}

/// RAM between the stack and what else is in use.
const SPARE: u32 = 0x2001_0000;
/// Exception number of the interrupt that runs the motor's tasks (SPI4).
const MOTOR_TASKS: u32 = 16 + 84;
/// SPI5: unused, no handler.
const STRAY: u32 = 85;

/// Run until the processor executes at this level: 0 the main program, else
/// the number of the exception.
fn run_to(s: &mut SlotSim, level: u32) {
    for _ in 0..200_000 {
        let cpu = &s.b.mcu.cpu;
        if cpu.ipsr & 0x1FF == level && cpu.regs.primask == 0 && cpu.regs.basepri == 0 {
            return;
        }
        let next = s.b.mcu.ns() + 500;
        s.b.run_until_ns(next);
    }
    panic!("the processor never ran at level {level}");
}

/// Redirect execution at the injection instant. The replacement code starts
/// outside the abandoned Thumb IT block and must run unconditionally.
fn go_to(s: &mut SlotSim, address: u32) {
    let cpu = &mut s.b.mcu.cpu;
    cpu.it_cond = 0;
    cpu.it_mask = 0;
    cpu.it_n = 0;
    cpu.it_idx = 0;
    cpu.regs.r[15] = address | 1;
    cpu.sleeping = false;
    s.b.mcu.sys.cpu_sleeping.set(false);
}

/// Fail like `None.expect(text)` there.
fn panic_with(s: &mut SlotSim, text: &str) {
    let expect =
        s.b.elf
            .symbols
            .iter()
            .find(|x| x.2.contains("option") && x.2.ends_with("expect_failed"));
    let expect = expect.expect("the panic of expect()").0;
    let (words, name) = (SPARE + 0x40, "test");
    for (i, b) in text.bytes().enumerate() {
        s.write8(SPARE + i as u32, b);
    }
    for (i, b) in name.bytes().chain([0]).enumerate() {
        s.write8(words + 0x20 + i as u32, b);
    }
    // The place in the source: file name, its length, line, column.
    for (i, w) in [words + 0x20, name.len() as u32, 1, 1]
        .into_iter()
        .enumerate()
    {
        s.write32(words + 4 * i as u32, w);
    }
    let r = &mut s.b.mcu.cpu.regs.r;
    (r[0], r[1], r[2]) = (SPARE, text.len() as u32, words);
    go_to(s, expect);
}

pub fn inject_fault(s: &mut SlotSim, fault: Fault) {
    let supervisor = matches!(fault, Fault::SupervisorPanic | Fault::SupervisorStall);
    run_to(s, if supervisor { MOTOR_TASKS } else { 0 });
    // `b .` and an undefined instruction.
    s.write32(SPARE + 0x80, 0xDE00_E7FE);
    match fault {
        Fault::Panic => panic_with(s, "injected"),
        Fault::SupervisorPanic => panic_with(s, "injected supervisor panic"),
        Fault::UndefinedInstruction => go_to(s, SPARE + 0x82),
        Fault::StrayInterrupt => {
            s.write32(0xE000_E200 + 4 * (STRAY / 32), 1 << (STRAY % 32));
            s.write32(0xE000_E100 + 4 * (STRAY / 32), 1 << (STRAY % 32));
        }
        Fault::SupervisorStall | Fault::ThreadStall => go_to(s, SPARE + 0x80),
        Fault::MaskedStall => {
            s.b.mcu.cpu.regs.primask = 1;
            go_to(s, SPARE + 0x80);
        }
        Fault::SectionStall => {
            s.b.mcu.cpu.regs.basepri = 0x10;
            go_to(s, SPARE + 0x80);
        }
    }
}

pub fn wait_for_stop(s: &mut SlotSim, msg: &str) {
    if let Err(e) = s.wait_for_clock(0, 50) {
        panic!("{msg}: {e}");
    }
}

pub fn clock_stays_stopped(s: &mut SlotSim) {
    for _ in 0..50 {
        s.run(100);
        assert_eq!(s.clock(), 0, "clock restarted after fault");
    }
}

pub fn fault_log_should_contain(s: &SlotSim, expected: &[&str]) {
    for t in expected {
        assert!(s.log_contains(t), "missing expected log {t}: {:?}", s.log());
    }
}

/// Advance one millisecond, observing the exception mask at the store of
/// the first fault cause. Reset clears BASEPRI before a host can sample it.
/// Resume each write watch without changing the instruction stream or time.
pub fn watch_stop_note(s: &mut SlotSim, basepri: &mut Option<u32>) {
    use cortexsim_core::mcu::Stop;
    const NOTE: u32 = RECORD + 8;
    let sys = s.b.mcu.sys.clone();
    let watch = sys.swd.add_watch(1, NOTE, 4);
    assert!(watch >= 0);
    let end = s.b.mcu.ns() + 1_000_000;
    loop {
        match s.b.run_until_ns(end) {
            Stop::Reached => break,
            Stop::Watch(NOTE, 1) => {
                if s.read32(NOTE) >> 12 & 7 != 0 {
                    assert_eq!(s.b.mcu.cpu.ipsr & 0x1ff, 16 + 30, "expected TIM4 IRQ");
                    assert!(basepri.replace(s.b.mcu.cpu.regs.basepri).is_none());
                }
                s.b.mcu.resume_watch();
            }
            other => panic!("unexpected simulation stop {other:?}"),
        }
    }
    sys.swd.remove_watch(watch as u32);
    s.log.as_mut().unwrap().poll(&s.b.mcu.mem);
    super::nothing_unmodelled(&sys);
}
