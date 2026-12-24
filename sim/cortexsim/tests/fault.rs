//! Faults made from outside, on the image as it ships: the fault stop, the boot-attempt record across resets, and the
//! supervisor deadline (TIM4 one-pulse, gating TIM5 through ITR2).
//!
//! A write watch on TIM4/TIM5 and TIM4's TRGO history show the feeds, stray
//! count writes and gate stops (`Deadline`).

mod common;
use common::*;

const DEMAND_HZ: u32 = hz::AUTO;
const RECORD: u32 = 0x2003_FFF0;
const TIM4: u32 = 0x4000_0800;
const TIM5: u32 = 0x4000_0C00;

/// Feeds, stray writes and gate stops of the deadline timer.
struct Deadline {
    log: Vec<(u64, u32, u32)>,
    since: u64,
}

#[derive(Debug)]
struct DeadlineStats {
    feeds: u64,
    last_feed_us: u64,
    stopped_count_writes: u64,
    gate_stops: u64,
}

impl Deadline {
    fn watch(s: &Sim) -> Self {
        s.b.mcu.sys.watch_writes(Some((TIM4, TIM5 + 0x400)));
        Deadline { log: vec![], since: s.b.mcu.now() }
    }

    fn stats(&mut self, s: &Sim) -> DeadlineStats {
        let sys = &s.b.mcu.sys;
        self.log.extend(sys.take_watched_writes());
        let counting = |c: u64| sys.p.f4.trgo_at(4, c);
        let us = |c: u64| sys.p.f4.clocks.borrow().ns(c) / 1000;
        let mut st = DeadlineStats { feeds: 0, last_feed_us: 0, stopped_count_writes: 0, gate_stops: 0 };
        let mut last_feed = None;
        for &(c, a, v) in &self.log {
            if a == TIM4 + 0x24 {
                if counting(c) {
                    st.feeds += 1;
                    last_feed = Some(c);
                } else {
                    st.stopped_count_writes += 1;
                }
            }
            // A start counts as a feed too (FanModel: CEN 0 -> 1).
            if a == TIM4 && v & 1 != 0 && !counting(c.saturating_sub(1)) {
                last_feed = Some(last_feed.map_or(c, |f: u64| f.max(c)));
            }
        }
        st.last_feed_us = last_feed.map_or(0, us);
        // Gate stops: TIM4 expiries (TRGO falls not caused by a CR1 write)
        // while the fan timer was enabled (CEN, CC2E, ARR != 0).
        let trgo = sys.p.f4.trgo.borrow()[4].clone();
        for &(c, level) in &trgo {
            if level || c < self.since {
                continue;
            }
            let software = self.log.iter().any(|&(w, a, _)| w == c && a == TIM4);
            if !software && tim5_enabled_at(&self.log, c) {
                st.gate_stops += 1;
            }
        }
        st
    }
}

/// TIM5's enable, replayed from the watched
/// writes (registers at their reset values before the first one).
fn tim5_enabled_at(log: &[(u64, u32, u32)], c: u64) -> bool {
    let (mut cr1, mut ccer, mut arr) = (0u32, 0u32, u32::MAX);
    for &(w, a, v) in log.iter().take_while(|w| w.0 <= c) {
        let _ = w;
        match a.wrapping_sub(TIM5) {
            0x00 => cr1 = v,
            0x20 => ccer = v,
            0x2C => arr = v,
            _ => {}
        }
    }
    cr1 & 1 != 0 && ccer & 0x10 != 0 && arr != 0
}

fn prepare_fault() -> Option<(Sim, Deadline)> {
    let s = prepare()?;
    let d = Deadline::watch(&s);
    Some((s, d))
}

fn record(s: &Sim) -> u32 {
    s.read32(RECORD)
}

fn start_healthy_fan(s: &mut Sim, failure: &str) {
    // The first start waits for the EEPROM read-out.
    if let Err(e) = s.wait_for_clock(DEMAND_HZ, FIRST_START_MS) {
        panic!("{failure}: {e}");
    }
    s.run_ms(300);
}

/// "Enter Through The Stand-In Loader": after the reset the core is
/// halted with RAM kept; the stand-in selects the slot's table, restores
/// the hand-off state and resumes the core in the loader epilogue.
fn enter_through_the_stand_in_loader(s: &mut Sim) {
    s.preset_stock_handoff();
    s.write32(0xE000_ED08, 0x0800_C200);
    s.install_loader_epilogue();
    s.b.mcu.halted = false;
}

/// The healthy mark needs an answer from the host: stand in for it.
fn answer_the_host(s: &mut Sim) {
    s.host_start();
    let now = s.host_now();
    s.host_wait_line("get_down", 4000, Some(now)).unwrap();
}

fn wait_for_fault_healthy_mark(s: &mut Sim) {
    answer_the_host(s);
    for _ in (0..5000).step_by(50) {
        if record(s) == 0xB07A_00FF {
            return;
        }
        s.host_run(50);
    }
    panic!("fault: healthy mark missing");
}

fn fault_reset_should_not_have_been_requested(s: &Sim, msg: &str) {
    assert_eq!(s.read32(0xE000_ED08), 0x0800_C400, "{msg}");
    assert!(!s.reset_requested(), "{msg} (reset log)");
}

#[derive(Clone, Copy)]
enum Fault {
    /// A panic in the main program.
    Panic,
    UndefinedInstruction,
    /// A request on a line without a handler.
    StrayInterrupt,
    /// A panic in the task that drives the motor.
    SupervisorPanic,
    /// That task never returns.
    SupervisorStall,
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
fn run_to(s: &mut Sim, level: u32) {
    for _ in 0..200_000 {
        let cpu = &s.b.mcu.cpu;
        if cpu.ipsr & 0x1FF == level && cpu.regs.primask == 0 && cpu.regs.basepri == 0 {
            return;
        }
        let next = s.b.mcu.ns() + 500;
        s.b.run_until_ns(next);
    }
    panic!("fault: the processor never ran at level {level}");
}

/// Go on at `address`, as after a call from where the program is.
fn go_to(s: &mut Sim, address: u32) {
    s.b.mcu.cpu.regs.r[15] = address | 1;
    s.b.mcu.cpu.sleeping = false;
    s.b.mcu.sys.cpu_sleeping.set(false);
}

/// Fail like `None.expect(text)` there.
fn panic_with(s: &mut Sim, text: &str) {
    let expect = s.b.elf.symbols.iter().find(|x| x.2.contains("option") && x.2.ends_with("expect_failed"));
    let expect = expect.expect("the panic of expect()").0;
    let (words, name) = (SPARE + 0x40, "test");
    for (i, b) in text.bytes().enumerate() {
        s.write8(SPARE + i as u32, b);
    }
    for (i, b) in name.bytes().chain([0]).enumerate() {
        s.write8(words + 0x20 + i as u32, b);
    }
    // The place in the source: file name, its length, line, column.
    for (i, w) in [words + 0x20, name.len() as u32, 1, 1].into_iter().enumerate() {
        s.write32(words + 4 * i as u32, w);
    }
    let r = &mut s.b.mcu.cpu.regs.r;
    (r[0], r[1], r[2]) = (SPARE, text.len() as u32, words);
    go_to(s, expect);
}

fn inject_fault(s: &mut Sim, fault: Fault) {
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
        Fault::SupervisorStall => go_to(s, SPARE + 0x80),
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

fn wait_for_stop(s: &mut Sim, msg: &str) {
    if let Err(e) = s.wait_for_clock(0, 50) {
        panic!("{msg}: {e}");
    }
}

fn clock_stays_stopped(s: &mut Sim) {
    for _ in 0..50 {
        s.run_ms(100);
        assert_eq!(s.clock(), 0, "fault: clock restarted after fault");
    }
}

fn timer_enabled(s: &Sim) -> bool {
    s.read32(TIM5) & 1 != 0 && s.read32(TIM5 + 0x20) & 0x10 != 0 && s.read32(TIM5 + 0x2C) != 0
}

/// Since the supervisor deadline gates the fan clock, a halted firmware
/// loses the clock within 20 ms anyway. The fault handler must not rely
/// on that: it disables the timer itself, before the gate acts and before a
/// reset, which would clear the timer too.
fn handler_stopped_the_timer(s: &Sim, d: &mut Deadline) {
    let gate_stops = d.stats(s).gate_stops;
    assert!(!tim5_enabled_at(&d.log, u64::MAX), "fault: handler did not stop the timer");
    assert_eq!(gate_stops, 0, "fault: the deadline gate stopped the clock before the handler did");
}

fn fault_before_mark_requests_reset(fault: Fault) {
    let Some((mut s, _d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    s.run_ms(1000);
    assert_eq!(record(&s), 0xB07A_01FE, "fault: wrong record");
    inject_fault(&mut s, fault);
    wait_for_stop(&mut s, "fault: clock did not stop within 50 ms");
    s.reset_should_have_been_requested("fault: no reset before the healthy mark");
    clock_stays_stopped(&mut s);
    assert_eq!(record(&s), 0xB07A_01FE, "fault: wrong record");
}

/// The firmware starts again, and the next start judges the stop (`restart.rs`).
fn fault_after_mark_requests_reset(fault: Fault, expected: &[&str]) {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    s.run_ms(1000);
    assert_eq!(s.clock(), DEMAND_HZ, "fault: fan not running before injection");
    wait_for_fault_healthy_mark(&mut s);
    inject_fault(&mut s, fault);
    wait_for_stop(&mut s, "fault: clock did not stop within 50 ms");
    s.reset_should_have_been_requested("fault: no reset after the healthy mark");
    handler_stopped_the_timer(&s, &mut d);
    clock_stays_stopped(&mut s);
    assert_eq!(record(&s), 0xB07A_00FF, "fault: wrong record");
    fault_log_should_contain(&s, expected);
}

fn fault_log_should_contain(s: &Sim, expected: &[&str]) {
    for t in expected {
        assert!(s.log_contains(t), "fault: missing expected log {t}: {:?}", s.log());
    }
}

fn running_fan_with_an_armed_deadline(s: &mut Sim, d: &mut Deadline) {
    start_healthy_fan(s, "deadline: fan did not start");
    s.run_ms(1000);
    wait_for_fault_healthy_mark(s);
    assert_eq!(s.clock(), DEMAND_HZ, "deadline: fan not running before the fault");
    let cr1 = s.read32(TIM4);
    let cr2 = s.read32(TIM4 + 4);
    assert!(cr1 & 1 != 0 && (cr2 >> 4) & 7 == 1, "deadline: precondition, the deadline timer is not counting");
    let feeds = d.stats(s).feeds;
    assert!(feeds > 100, "deadline: precondition, the supervisor is not feeding the deadline ({feeds})");
}

/// The fan clock has no transitions later than 20 ms after the last feed.
fn clock_stopped_within_the_deadline_of_the_last_feed(s: &Sim, d: &mut Deadline) {
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    let st = d.stats(s);
    let fed = st.last_feed_us as i64;
    assert!((0..=20_100).contains(&(stopped - fed)), "deadline: clock outlived the deadline ({} us after the last feed)", stopped - fed);
    assert_eq!(st.stopped_count_writes, 1, "deadline: the count of the stopped deadline timer was rewritten");
}

/// Steps 1 ms at a time until TIM4 has cleared CR1.CEN. Until then the
/// fan clock must run; within 1 ms after it the clock must have stopped
/// at a time that agrees with the observation.
fn wait_for_timer_expiry(s: &mut Sim, max_ms: u64, failure: &str) {
    let mut counting = true;
    for _ in 0..max_ms {
        counting = s.read32(TIM4) & 1 != 0;
        if !counting {
            break;
        }
        assert_eq!(s.clock(), DEMAND_HZ, "deadline: clock stopped while the deadline timer was still counting");
        s.run_ms(1);
    }
    assert!(!counting, "{failure}");
    let observed = s.now_us() as i64;
    s.run_ms(1);
    assert_eq!(s.clock(), 0, "{failure}");
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    assert!((-50..=1100).contains(&(observed - stopped)), "deadline: model stop time {stopped} disagrees with the timer expiry observed by {observed}");
}

#[test]
fn three_faulting_starts_end_in_the_loader_window() {
    let Some((mut s, _d)) = prepare_fault() else { return };
    for expected in [0xB07A_01FEu32, 0xB07A_02FD, 0xB07A_03FC] {
        let resets = s.b.reset_log.len();
        enter_through_the_stand_in_loader(&mut s);
        start_healthy_fan(&mut s, "fault: fan did not start");
        s.run_ms(1000);
        assert_eq!(record(&s), expected, "fault: wrong record");
        inject_fault(&mut s, Fault::Panic);
        wait_for_stop(&mut s, "fault: clock did not stop within 50 ms");
        s.reset_should_have_been_requested("fault: no reset before the healthy mark");
        assert_eq!(s.b.reset_log.len(), resets + 1, "fault: no reset before the healthy mark");
        assert_eq!(record(&s), expected, "fault: record lost across the simulated reset");
    }
    // Restore the loader hand-off and its SysTick return vector for the
    // fourth entry.
    enter_through_the_stand_in_loader(&mut s);
    s.b.mcu.load(&0x4770u16.to_le_bytes(), 0x0800_0120);
    s.b.mcu.load(&0x0800_0121u32.to_le_bytes(), 0x0800_003C);
    // RunEpisodes counts from power-on, so compare with the count at the entry.
    let episodes = s.episodes();
    s.run_ms(200);
    assert_eq!(s.pc(), 0x0800_010C, "fault: loader did not regain control after three faulting starts");
    assert_eq!(s.read32(0xE000_ED08), 0x0800_0000);
    assert_eq!(s.read32(0xE000_E010) & 7, 7);
    assert_eq!(s.b.mcu.cpu.regs.primask, 0);
    assert_eq!(s.b.mcu.cpu.regs.r[13], 0x2000_1000);
    assert_eq!(record(&s), 0xB07A_00FF, "fault: wrong record");
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), episodes, "fault: fan started during the loader window");
    assert_eq!(s.read32(0x4001_100C) & 0x2000, 0x2000);
    s.run_ms(3500);
    assert_eq!(record(&s), 0xB07A_00FF, "fault: wrong record");
    assert_eq!(s.pc(), 0x0800_010C, "fault: loader did not regain control after three faulting starts");
    assert_eq!(s.episodes(), episodes, "fault: fan started during the loader window");
}

#[test]
fn a_panic_before_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_before_mark_requests_reset(Fault::Panic);
}

#[test]
fn an_undefined_instruction_before_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_before_mark_requests_reset(Fault::UndefinedInstruction);
}

#[test]
fn an_unexpected_interrupt_before_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_before_mark_requests_reset(Fault::StrayInterrupt);
}

#[test]
fn a_supervisor_panic_before_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_before_mark_requests_reset(Fault::SupervisorPanic);
}

#[test]
fn a_supervisor_stall_before_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_before_mark_requests_reset(Fault::SupervisorStall);
}

#[test]
fn a_critical_section_stall_before_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_before_mark_requests_reset(Fault::SectionStall);
}

#[test]
fn a_fault_with_a_damaged_record_halts() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    s.run_ms(1000);
    s.write32(RECORD, 0x1234_5678);
    inject_fault(&mut s, Fault::Panic);
    wait_for_stop(&mut s, "fault: clock did not stop within 50 ms");
    fault_reset_should_not_have_been_requested(&s, "fault: reset requested without a valid record");
    handler_stopped_the_timer(&s, &mut d);
    clock_stays_stopped(&mut s);
    assert_eq!(record(&s), 0x1234_5678, "fault: wrong record");
}

#[test]
fn a_fault_silences_the_buzzer() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    wait_for_fault_healthy_mark(&mut s);
    // Without a valid record it halts, so that what the handler did can be seen.
    s.write32(RECORD, 0x1234_5678);
    s.establish();
    // The panel chirps on the key going down: inject while it sounds.
    s.button(true);
    let mut on = false;
    for _ in (0..100).step_by(2) {
        s.run_ms(2);
        on = s.buzzer_sounding();
        if on {
            break;
        }
    }
    assert!(on, "fault: buzzer did not start");
    inject_fault(&mut s, Fault::Panic);
    wait_for_stop(&mut s, "fault: clock did not stop within 50 ms");
    handler_stopped_the_timer(&s, &mut d);
    fault_reset_should_not_have_been_requested(&s, "fault: reset requested without a valid record");
    assert_eq!(s.read32(0x4001_043C), 0, "fault: buzzer not silenced");
    s.button(false);
    for _ in 0..20 {
        s.run_ms(100);
        assert!(!s.buzzer_sounding(), "fault: buzzer restarted");
        assert_eq!(s.clock(), 0);
    }
    fault_log_should_contain(&s, &["fault: panic", "injected"]);
}

#[test]
fn s3a_panic_stops_the_clock_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::Panic, &["fault: panic", "injected"]);
}

/// The core escalates the disabled UsageFault to HardFault, as ARMv7-M says:
/// the log names the HardFault (CortexSim's docs/SCENARIO_TIMING.md).
#[test]
fn s3a_undefined_instruction_stops_the_clock_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::UndefinedInstruction, &["fault: HardFault"]);
}

#[test]
fn s3a_unexpected_interrupt_stops_the_clock_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::StrayInterrupt, &["fault: unexpected interrupt 85"]);
}

/// Jumps to the handler code with an exhausted stack; does not exercise
/// CPU exception entry.
#[test]
fn s3a_hardfault_entry_with_an_exhausted_stack_stops_the_clock() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    s.run_ms(1000);
    wait_for_fault_healthy_mark(&mut s);
    // Without a valid record it halts, so that what the handler did can be seen.
    s.write32(RECORD, 0x1234_5678);
    assert_eq!(s.clock(), DEMAND_HZ, "fault: fan not running before injection");
    let pc = s.symbol("HardFault") & !1;
    let top = s.symbol("_stack_start") as i64;
    // In thread mode a pending interrupt may enter first and stack below
    // SRAM, so the core is put at the
    // HardFault's own level (IPSR 3, priority -1, no frame pushed), as on
    // entry: nothing preempts the handler (CortexSim's docs/SCENARIO_TIMING.md).
    s.b.mcu.sys.p.nvic.borrow_mut().push_active(-13);
    s.b.mcu.sys.vect_active.set(3);
    s.b.mcu.cpu.ipsr = 3;
    {
        let r = &mut s.b.mcu.cpu.regs;
        r.r[13] = 0x2000_0000;
        r.msp = 0x2000_0000;
        r.r[15] = pc | 1;
    }
    // The core may be asleep in the idle loop's WFI; a new PC runs now.
    s.b.mcu.cpu.sleeping = false;
    s.b.mcu.sys.cpu_sleeping.set(false);
    wait_for_stop(&mut s, "fault: clock did not stop within 50 ms");
    handler_stopped_the_timer(&s, &mut d);
    let sp = s.b.mcu.cpu.regs.r[13] as i64;
    assert!(top - 4096 <= sp && sp <= top, "fault: MSP was not reloaded near stack start");
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: HardFault"]);
    fault_reset_should_not_have_been_requested(&s, "fault: reset requested without a valid record");
}

#[test]
fn s3a_panic_in_the_supervisor_executor_stops_the_clock_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::SupervisorPanic, &["fault: panic", "injected supervisor panic"]);
}

#[test]
fn fault_after_door_open_does_not_restart() {
    let Some((mut s, _d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    s.run_ms(1000);
    wait_for_fault_healthy_mark(&mut s);
    // Without a valid record it halts, so that what the handler did can be seen.
    s.write32(RECORD, 0x1234_5678);
    s.b.set_door(true);
    wait_for_stop(&mut s, "fault: door did not stop clock");
    inject_fault(&mut s, Fault::Panic);
    s.run_ms(50);
    s.b.set_door(false);
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: panic", "injected"]);
    fault_reset_should_not_have_been_requested(&s, "fault: reset requested without a valid record");
}

#[test]
fn control_fan_runs_for_five_seconds() {
    let Some((mut s, _d)) = prepare_fault() else { return };
    start_healthy_fan(&mut s, "fault: fan did not start");
    for _ in 0..50 {
        s.run_ms(100);
        assert_eq!(s.clock(), DEMAND_HZ, "fault: control fan stopped");
    }
}

/// TIM5 SMCR selects gated mode on ITR2 (TIM4), TIM4 exports its enable
/// as TRGO in one-pulse mode.
#[test]
fn fan_timer_is_gated_by_the_deadline_timer() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    assert_eq!(s.read32(TIM5 + 8) & 0x77, 0x25, "deadline: fan timer is not gated");
    assert_eq!(s.read32(TIM4) & 0x9, 0x9, "deadline: TIM4 is not counting in one-pulse mode");
    assert_eq!(d.stats(&s).gate_stops, 0, "deadline: hardware gate stop count");
}

/// The compare (tick) interrupt is lost; the deadline interrupt still
/// fires and runs the fault stop.
#[test]
fn s3b_lost_supervisor_tick_stops_the_clock_and_requests_a_reset() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    let lost = s.now_us() as i64;
    // TIM4 DIER: CC1IE off, UIE on.
    s.write32(TIM4 + 0x0C, 0x1);
    wait_for_timer_expiry(&mut s, 50, "deadline: clock did not stop within 50 ms");
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    assert!((0..=50_000).contains(&(stopped - lost)), "deadline: clock did not stop within 50 ms");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    s.run_ms(10);
    d.stats(&s);
    assert!(!tim5_enabled_at(&d.log, u64::MAX), "deadline: the interrupt path did not stop the timer");
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: supervisor deadline missed"]);
    s.reset_should_have_been_requested("deadline: no reset after the stop");
}

/// Neither the tick nor the deadline interrupt arrives: the supervisor
/// sleeps forever and only the gate acts.
#[test]
fn s3b_lost_timer_interrupts_close_the_hardware_gate() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    let lost = s.now_us() as i64;
    s.write32(TIM4 + 0x0C, 0x0);
    wait_for_timer_expiry(&mut s, 50, "deadline: clock did not stop within 50 ms");
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    assert!((0..=50_000).contains(&(stopped - lost)), "deadline: clock did not stop within 50 ms");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    assert_eq!(d.stats(&s).gate_stops, 1, "deadline: hardware gate stop count");
    assert!(timer_enabled(&s), "deadline: something other than the gate stopped the timer");
    clock_stays_stopped(&mut s);
    s.reset_should_have_been_requested("deadline: the watchdog did not end the hang");
}

/// The supervisor spins at its own priority with interrupts enabled (e.g.
/// a log call that never returns).
#[test]
fn s3b_stalled_supervisor_is_preempted_by_the_deadline_interrupt() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    inject_fault(&mut s, Fault::SupervisorStall);
    wait_for_timer_expiry(&mut s, 200, "deadline: clock did not stop after the supervisor stalled");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    s.run_ms(10);
    d.stats(&s);
    assert!(!tim5_enabled_at(&d.log, u64::MAX), "deadline: the interrupt path did not stop the timer");
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: supervisor deadline missed"]);
    s.reset_should_have_been_requested("deadline: no reset after the stop");
}

/// Critical sections raise BASEPRI to priority 1 (0x10). Any other line
/// left at priority 0 could run its handler inside a critical section and
/// corrupt what the section protects.
#[test]
fn only_the_supervisor_deadline_is_above_the_critical_section_mask() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    for word in 0..25u32 {
        let value = s.read32(0xE000_E400 + 4 * word);
        for byte in 0..4 {
            let line = 4 * word + byte;
            if line > 96 {
                break;
            }
            let priority = (value >> (8 * byte)) & 0xFF;
            if line == 30 {
                assert_eq!(priority, 0, "priorities: the supervisor deadline is not above the critical-section mask");
            } else {
                assert!(priority >= 0x10, "priorities: interrupt line {line} is above the critical-section mask");
            }
        }
    }
}

/// Thread-mode code enters a critical section and never leaves it. The
/// supervisor, its tick and the time base are all held off; the deadline
/// interrupt is above the mask, so the fault stop still runs.
#[test]
fn s3b_supervisor_starved_by_a_critical_section_is_stopped_by_the_deadline_interrupt() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    inject_fault(&mut s, Fault::SectionStall);
    wait_for_timer_expiry(&mut s, 200, "deadline: clock did not stop inside a critical section");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    s.run_ms(10);
    d.stats(&s);
    assert!(!tim5_enabled_at(&d.log, u64::MAX), "deadline: the interrupt path did not stop the timer inside a critical section");
    clock_stays_stopped(&mut s);
    s.reset_should_have_been_requested("deadline: no reset after the stop");
}

/// Every interrupt is masked (PRIMASK) and the CPU spins: no handler can
/// run, the gate alone removes the fan clock.
#[test]
fn s3b_masked_interrupts_close_the_hardware_gate() {
    let Some((mut s, mut d)) = prepare_fault() else { return };
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    inject_fault(&mut s, Fault::MaskedStall);
    wait_for_timer_expiry(&mut s, 200, "deadline: clock did not stop with interrupts masked");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    assert_eq!(d.stats(&s).gate_stops, 1, "deadline: hardware gate stop count");
    assert!(timer_enabled(&s), "deadline: something other than the gate stopped the timer");
    clock_stays_stopped(&mut s);
    s.reset_should_have_been_requested("deadline: the watchdog did not end the hang");
}
