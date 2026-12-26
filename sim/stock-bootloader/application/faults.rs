//! Direct handler entry checks stop ordering without injecting an exception frame.
use super::*;

fn early_fault(exception: usize) {
    let slot = packed();
    let mut m = isolated(&slot);
    m.mcu.cpu.regs.r[15] = word(&slot, 0x200 + 4 * exception);
    let mut trace = Trace::new(&m, word(&slot, 0x200));
    let mut pcs = [0; 20];
    for pc in &mut pcs {
        trace.step(&mut m);
        *pc = m.pc();
    }
    trace.finish(&m);
    assert!(trace.only_word_stores);
    assert_eq!(trace.writes, [(AIRCR, RESET_REQUEST)]);
    assert!(masked(&m));
    assert!(pcs[15..].iter().all(|&pc| pc == pcs[15]));
}

#[test]
fn nmi() {
    early_fault(2)
}

#[test]
fn hard_fault() {
    early_fault(3)
}

#[test]
fn memory_fault() {
    early_fault(4)
}

#[test]
fn bus_fault() {
    early_fault(5)
}

#[test]
fn usage_fault() {
    early_fault(6)
}

const TIMER: u32 = 0x4000_0c00;
const CCER: u32 = TIMER + 0x20;

fn start_runtime(m: &mut Machine, slot: &[u8]) {
    enter(m, slot);
    restore_stack(m, slot);
    let mut trace = Trace::new(m, word(slot, 0x200));
    trace.until(m, 100_000, |_, t| t.writes.last() == Some(&(VTOR, RUNTIME)));
    trace.finish(m);
    assert_eq!(m.reg(VTOR), RUNTIME);
}

/// Synchronous entry exercises the actual handler. Stacking and exception
/// arbitration are separate from the stop and reset sequence checked here.
fn exercise(m: &mut Machine, slot: &[u8], exception: usize, reset: bool) {
    let before = record(m);
    // The program has selected its vector table but has yet to initialize
    // the timers. Clock TIM5 for the fan, TIM8 for the buzzer and TIM2
    // for diagnostic timestamps. Supply an active output to expose a missed stop.
    let enabled = m.reg(RCC + 0x40);
    m.mcu.mem.write32(RCC + 0x40, enabled | 1 | 1 << 3);
    let enabled = m.reg(RCC + 0x44);
    m.mcu.mem.write32(RCC + 0x44, enabled | 1 << 1);
    m.mcu.mem.write32(TIMER, 1);
    m.mcu.mem.write32(CCER, 0x10);
    assert_eq!(m.reg(TIMER) & 1, 1);
    assert_eq!(m.reg(CCER) & 0x10, 0x10);
    m.mcu.cpu.regs.r[15] = word(slot, 0x400 + exception * 4);
    let watch = m.mcu.sys.swd.add_watch(1, RAM, 0x1000);
    assert!(watch >= 0);
    m.registers.clear();
    m.mcu.sys.take_watched_writes();
    // With no pending flash operations an unexpected RAM write would
    // trip the watch and fail the run before either expected exit.
    let outcome = m.run_for(if reset { 125 } else { 20 });
    m.mcu.sys.swd.remove_watch(watch as u32);
    m.check();
    assert!(masked(m));
    assert!(m.changes.operations.is_empty());
    assert_eq!(record(m), before);
    let control: Vec<_> = m
        .registers
        .iter()
        .filter(|r| r.1 == TIMER || r.1 == CCER)
        .collect();
    assert!(
        control.len() >= if reset { 2 } else { 10 },
        "only {} stop writes",
        control.len()
    );
    let (pairs, remainder) = control.as_chunks::<2>();
    assert!(remainder.is_empty());
    for [channel, timer] in pairs {
        assert_eq!((channel.1, timer.1), (CCER, TIMER));
        assert_eq!(channel.2 & 0x10, 0);
        assert_eq!(timer.2 & 1, 0);
    }
    assert_eq!(m.reg(TIMER) & 1, 0);
    assert_eq!(m.reg(CCER) & 0x10, 0);
    let request = m.registers.iter().position(|r| r.1 == AIRCR);
    if reset {
        assert_eq!(outcome, Exit::Reset);
        let last = m
            .registers
            .iter()
            .rposition(|r| (TIMER..TIMER + 0x400).contains(&r.1))
            .unwrap();
        assert!(last < request.expect("missing reset request"));
    } else {
        assert_eq!(outcome, Exit::Limit);
        assert!(request.is_none());
    }
}

fn inject(exception: usize, attempt: Option<u8>) {
    let slot = packed();
    let mut m = Machine::new(stock(), 0, &slot, &[], Host::silent());
    start_runtime(&mut m, &slot);
    set_record(&mut m, attempt.map(encoded).unwrap_or(0x1234_5678));
    exercise(&mut m, &slot, exception, attempt.is_some());
}

macro_rules! faults {
    ($($name:ident => ($exception:literal, $attempt:expr);)*) => {
        $(
            #[test]
            #[ignore = "requires a local 3H flash capture"]
            fn $name() {
                inject($exception, $attempt)
            }
        )*
    };
}
faults! {
    nmi_with_zero_count => (2, Some(0));
    nmi_first_start => (2, Some(1));
    nmi_second_start => (2, Some(2));
    nmi_third_start => (2, Some(3));
    nmi_with_damaged_record => (2, None);
    hard_fault_with_zero_count => (3, Some(0));
    hard_fault_first_start => (3, Some(1));
    hard_fault_second_start => (3, Some(2));
    hard_fault_third_start => (3, Some(3));
    hard_fault_with_damaged_record => (3, None);
}

#[test]
#[ignore = "requires a local 3H flash capture"]
fn three_faulting_starts_reopen_the_window() {
    let slot = packed();
    let mut m = Machine::new(stock(), 0, &slot, &[], Host::silent());
    for count in 1..=3 {
        start_runtime(&mut m, &slot);
        assert_eq!(record(&m), encoded(count));
        exercise(&mut m, &slot, 3, true);
        m.reboot(true);
        assert_eq!(record(&m), encoded(count));
    }
    attempts::silent_recovery(&mut m, &slot);
}
