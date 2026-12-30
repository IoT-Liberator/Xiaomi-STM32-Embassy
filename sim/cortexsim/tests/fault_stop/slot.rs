//! The 3H's fault stop: a fault, a panic or a hang stops the fan at once and asks for a
//! reset, and the record of failed starts lives through it. Three starts that end so give way
//! to the loader. `restart.rs` has what comes after the reset on all five models.

use crate::harness::deadline_timer::{tim5_enabled_at, Deadline};
use crate::harness::faults::*;
use crate::harness::sim::{MiioLink, SlotSim};

/// After the reset the core is halted with RAM kept: select the slot's table, restore
/// what the loader leaves behind and resume the core at the loader's end.
fn enter_through_the_stand_in_loader(s: &mut SlotSim) {
    s.preset_stock_handoff();
    s.write32(0xE000_ED08, 0x0800_C200);
    s.install_loader_epilogue();
    s.b.mcu.halted = false;
}

fn fault_reset_should_not_have_been_requested(s: &SlotSim, msg: &str) {
    assert_eq!(s.read32(0xE000_ED08), 0x0800_C400, "{msg}");
    assert!(!s.reset_requested(), "{msg} (reset log)");
}

/// Since the supervisor deadline gates the fan clock, a halted firmware
/// loses the clock within 20 ms anyway. The fault handler must not rely
/// on that: it disables the timer itself, before the gate acts and before a
/// reset, which would clear the timer too.
fn handler_stopped_the_timer(s: &SlotSim, d: &mut Deadline) {
    let gate_stops = d.stats(s).gate_stops;
    assert!(
        !tim5_enabled_at(&d.log, u64::MAX),
        "handler did not stop the timer"
    );
    assert_eq!(
        gate_stops, 0,
        "the deadline gate stopped the clock before the handler did"
    );
}

fn fault_before_mark_requests_reset(fault: Fault) {
    let (mut s, _d) = prepare_fault();
    wait_for_fan_start(&mut s, "fan did not start");
    assert_eq!(record(&s), 0xB07A_01FE, "wrong record");
    inject_fault(&mut s, fault);
    wait_for_stop(&mut s, "clock did not stop within 50 ms");
    s.reset_should_have_been_requested("no reset before the healthy mark");
    clock_stays_stopped(&mut s);
    assert_eq!(record(&s), 0xB07A_01FE, "wrong record");
}

/// A critical section can already own an RTT frame. BASEPRI models that
/// boundary without depending on the logger's private memory layout.
#[test]
fn a_fault_inside_a_critical_section_preserves_the_reason_without_logging() {
    let (mut s, mut d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    wait_for_fault_healthy_mark(&mut s);
    inject_fault(&mut s, Fault::UndefinedInstruction);
    s.b.mcu.cpu.regs.basepri = 0x10;
    wait_for_stop(&mut s, "clock did not stop within 50 ms");
    s.reset_should_have_been_requested("no reset in critical section");
    handler_stopped_the_timer(&s, &mut d);
    let note = s.read32(0x2003_fff8);
    assert_eq!(note >> 16, 0x4e07, "missing retained note");
    assert_eq!((note >> 12) & 7, 2, "wrong retained fault cause");
    assert!(
        !s.log_contains("fault: HardFault"),
        "re-entered diagnostics in critical section"
    );
}

/// The firmware starts again, and the next start judges the stop (`restart.rs`).
fn fault_after_mark_requests_reset(fault: Fault, expected: &[&str]) {
    let (mut s, mut d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    s.run(1000);
    assert_eq!(s.clock(), DEMAND_HZ, "fan not running before injection");
    wait_for_fault_healthy_mark(&mut s);
    inject_fault(&mut s, fault);
    wait_for_stop(&mut s, "clock did not stop within 50 ms");
    s.reset_should_have_been_requested("no reset after the healthy mark");
    handler_stopped_the_timer(&s, &mut d);
    clock_stays_stopped(&mut s);
    assert_eq!(record(&s), 0xB07A_00FF, "wrong record");
    fault_log_should_contain(&s, expected);
}

#[test]
fn three_faulting_starts_end_in_the_loader_window() {
    let (mut s, _d) = prepare_fault();
    for expected in [0xB07A_01FEu32, 0xB07A_02FD, 0xB07A_03FC] {
        let resets = s.b.reset_log.len();
        enter_through_the_stand_in_loader(&mut s);
        wait_for_fan_start(&mut s, "fan did not start");
        assert_eq!(record(&s), expected, "wrong record");
        inject_fault(&mut s, Fault::Panic);
        wait_for_stop(&mut s, "clock did not stop within 50 ms");
        s.reset_should_have_been_requested("no reset before the healthy mark");
        assert_eq!(
            s.b.reset_log.len(),
            resets + 1,
            "no reset before the healthy mark"
        );
        assert_eq!(
            record(&s),
            expected,
            "record lost across the simulated reset"
        );
    }
    // Restore the loader hand-off and its SysTick return vector for the
    // fourth entry.
    enter_through_the_stand_in_loader(&mut s);
    s.b.mcu.load(&0x4770u16.to_le_bytes(), 0x0800_0120);
    s.b.mcu.load(&0x0800_0121u32.to_le_bytes(), 0x0800_003C);
    // The starts of the fan count from power-on, so compare with the count at the entry.
    let episodes = s.episodes();
    s.run(200);
    assert_eq!(
        s.pc(),
        0x0800_010C,
        "loader did not regain control after three faulting starts"
    );
    assert_eq!(s.read32(0xE000_ED08), 0x0800_0000);
    assert_eq!(s.read32(0xE000_E010) & 7, 7);
    assert_eq!(s.b.mcu.cpu.regs.primask, 0);
    assert_eq!(s.b.mcu.cpu.regs.r[13], 0x2000_1000);
    assert_eq!(record(&s), 0xB07A_00FF, "wrong record");
    assert_eq!(s.clock(), 0);
    assert_eq!(
        s.episodes(),
        episodes,
        "fan started during the loader window"
    );
    assert_eq!(s.read32(0x4001_100C) & 0x2000, 0x2000);
    s.run(3500);
    assert_eq!(record(&s), 0xB07A_00FF, "wrong record");
    assert_eq!(
        s.pc(),
        0x0800_010C,
        "loader did not regain control after three faulting starts"
    );
    assert_eq!(
        s.episodes(),
        episodes,
        "fan started during the loader window"
    );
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
    let (mut s, mut d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    s.run(1000);
    s.write32(RECORD, 0x1234_5678);
    inject_fault(&mut s, Fault::Panic);
    wait_for_stop(&mut s, "clock did not stop within 50 ms");
    fault_reset_should_not_have_been_requested(&s, "reset requested without a valid record");
    handler_stopped_the_timer(&s, &mut d);
    clock_stays_stopped(&mut s);
    assert_eq!(record(&s), 0x1234_5678, "wrong record");
}

#[test]
fn a_fault_silences_the_buzzer() {
    let (mut s, mut d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    wait_for_fault_healthy_mark(&mut s);
    // Without a valid record it halts, so that what the handler did can be seen.
    s.write32(RECORD, 0x1234_5678);
    s.host_start();
    s.establish();
    // The panel chirps on the key going down: inject while it sounds.
    s.button(true);
    let mut on = false;
    for _ in (0..100).step_by(2) {
        s.run(2);
        on = s.buzzer_sounding();
        if on {
            break;
        }
    }
    assert!(on, "buzzer did not start");
    inject_fault(&mut s, Fault::Panic);
    wait_for_stop(&mut s, "clock did not stop within 50 ms");
    handler_stopped_the_timer(&s, &mut d);
    fault_reset_should_not_have_been_requested(&s, "reset requested without a valid record");
    assert_eq!(s.read32(0x4001_043C), 0, "buzzer not silenced");
    s.button(false);
    for _ in 0..20 {
        s.run(100);
        assert!(!s.buzzer_sounding(), "buzzer restarted");
        assert_eq!(s.clock(), 0);
    }
    fault_log_should_contain(&s, &["fault: panic"]);
}

#[test]
fn a_panic_after_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::Panic, &["fault: panic"]);
}

/// The core escalates the disabled UsageFault to HardFault, as ARMv7-M says:
/// the log names the HardFault (CortexSim's docs/SCENARIO_TIMING.md).
#[test]
fn an_undefined_instruction_after_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::UndefinedInstruction, &["fault: HardFault"]);
}

#[test]
fn an_unexpected_interrupt_after_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::StrayInterrupt, &["fault: unexpected interrupt 85"]);
}

/// Jumps to the handler code with an exhausted stack; does not exercise
/// CPU exception entry.
#[test]
fn hardfault_entry_with_an_exhausted_stack_stops_the_clock() {
    let (mut s, mut d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    s.run(1000);
    wait_for_fault_healthy_mark(&mut s);
    // Without a valid record it halts, so that what the handler did can be seen.
    s.write32(RECORD, 0x1234_5678);
    assert_eq!(s.clock(), DEMAND_HZ, "fan not running before injection");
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
    wait_for_stop(&mut s, "clock did not stop within 50 ms");
    handler_stopped_the_timer(&s, &mut d);
    let sp = s.b.mcu.cpu.regs.r[13] as i64;
    assert!(
        top - 4096 <= sp && sp <= top,
        "MSP was not reloaded near stack start"
    );
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: HardFault"]);
    fault_reset_should_not_have_been_requested(&s, "reset requested without a valid record");
}

#[test]
fn a_supervisor_panic_after_the_healthy_mark_stops_the_fan_and_requests_a_reset() {
    fault_after_mark_requests_reset(Fault::SupervisorPanic, &["fault: panic"]);
}

#[test]
fn a_fault_behind_an_open_door_does_not_restart_the_fan() {
    let (mut s, _d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    s.run(1000);
    wait_for_fault_healthy_mark(&mut s);
    // Without a valid record it halts, so that what the handler did can be seen.
    s.write32(RECORD, 0x1234_5678);
    s.b.set_door(true);
    wait_for_stop(&mut s, "door did not stop clock");
    inject_fault(&mut s, Fault::Panic);
    s.run(50);
    s.b.set_door(false);
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: panic"]);
    fault_reset_should_not_have_been_requested(&s, "reset requested without a valid record");
}

#[test]
fn the_fan_keeps_running_without_a_fault() {
    let (mut s, _d) = prepare_fault();
    start_healthy_fan(&mut s, "fan did not start");
    for _ in 0..50 {
        s.run(100);
        assert_eq!(s.clock(), DEMAND_HZ, "the fan stopped");
    }
}
