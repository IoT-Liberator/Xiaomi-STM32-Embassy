//! The 3H's supervisor deadline: when the task that drives the motor comes too late, TIM4
//! closes the gate of the fan clock and its interrupt runs the fault stop, whatever else is
//! masked or hangs (docs/apps/purifier/motor-deadlines.md).

use crate::harness::deadline_timer::{tim5_enabled_at, timer_enabled, Deadline, TIM4, TIM5};
use crate::harness::faults::*;
use crate::harness::sim::{MiioLink, SlotSim};

fn running_fan_with_an_armed_deadline(s: &mut SlotSim, d: &mut Deadline) {
    start_healthy_fan(s, "fan did not start");
    s.run(1000);
    wait_for_fault_healthy_mark(s);
    assert_eq!(s.clock(), DEMAND_HZ, "fan not running before the fault");
    let cr1 = s.read32(TIM4);
    let cr2 = s.read32(TIM4 + 4);
    assert!(
        cr1 & 1 != 0 && (cr2 >> 4) & 7 == 1,
        "precondition, the deadline timer is not counting"
    );
    let feeds = d.stats(s).feeds;
    assert!(
        feeds > 100,
        "precondition, the supervisor is not feeding the deadline ({feeds})"
    );
}

/// The fan clock has no transitions later than 20 ms after the last feed.
fn clock_stopped_within_the_deadline_of_the_last_feed(s: &SlotSim, d: &mut Deadline) {
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    let st = d.stats(s);
    let fed = st.last_feed_us as i64;
    assert!(
        (0..=20_100).contains(&(stopped - fed)),
        "clock outlived the deadline ({} us after the last feed)",
        stopped - fed
    );
    assert_eq!(
        st.stopped_count_writes, 1,
        "the count of the stopped deadline timer was rewritten"
    );
}

/// Steps 1 ms at a time until TIM4 has cleared CR1.CEN. Until then the
/// fan clock must run; within 1 ms after it the clock must have stopped
/// at a time that agrees with the observation.
fn wait_for_timer_expiry(s: &mut SlotSim, max_ms: u64, failure: &str) {
    wait_with(s, max_ms, failure, |s| s.run(1));
}

fn wait_with(s: &mut SlotSim, max_ms: u64, failure: &str, mut tick: impl FnMut(&mut SlotSim)) {
    let mut counting = true;
    for _ in 0..max_ms {
        counting = s.read32(TIM4) & 1 != 0;
        if !counting {
            break;
        }
        assert_eq!(
            s.clock(),
            DEMAND_HZ,
            "clock stopped while the deadline timer was still counting"
        );
        tick(s);
    }
    assert!(!counting, "{failure}");
    let observed = s.now_us() as i64;
    tick(s);
    assert_eq!(s.clock(), 0, "{failure}");
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    assert!(
        (-50..=1100).contains(&(observed - stopped)),
        "model stop time {stopped} disagrees with the timer expiry observed by {observed}"
    );
}

/// TIM5 SMCR selects gated mode on ITR2 (TIM4), TIM4 exports its enable
/// as TRGO in one-pulse mode.
#[test]
fn fan_timer_is_gated_by_the_deadline_timer() {
    let (mut s, mut d) = prepare_fault();
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    assert_eq!(s.read32(TIM5 + 8) & 0x77, 0x25, "fan timer is not gated");
    assert_eq!(
        s.read32(TIM4) & 0x9,
        0x9,
        "TIM4 is not counting in one-pulse mode"
    );
    assert_eq!(d.stats(&s).gate_stops, 0, "hardware gate stop count");
}

/// The compare (tick) interrupt is lost; the deadline interrupt still
/// fires and runs the fault stop.
#[test]
fn lost_supervisor_tick_stops_the_clock_and_requests_a_reset() {
    lost_tick(None);
}

/// Hold thread mode in each execution context so both diagnostic contracts
/// are mandatory at every clock rate, independent of instruction alignment.
#[test]
fn an_unmasked_lost_tick_reports_the_deadline() {
    lost_tick(Some(Fault::ThreadStall));
}

#[test]
fn a_lost_tick_in_a_critical_section_records_the_cause_without_rtt() {
    lost_tick(Some(Fault::SectionStall));
}

fn lost_tick(context: Option<Fault>) {
    let (mut s, mut d) = prepare_fault();
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    if let Some(fault) = context {
        inject_fault(&mut s, fault);
    }
    let lost = s.now_us() as i64;
    // TIM4 DIER: CC1IE off, UIE on.
    s.write32(TIM4 + 0x0C, 0x1);
    let mut mask = None;
    wait_with(&mut s, 50, "clock did not stop within 50 ms", |s| {
        watch_stop_note(s, &mut mask);
    });
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    assert!(
        (0..=50_000).contains(&(stopped - lost)),
        "clock did not stop within 50 ms"
    );
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    s.run(10);
    d.stats(&s);
    assert!(
        !tim5_enabled_at(&d.log, u64::MAX),
        "the interrupt path did not stop the timer"
    );
    clock_stays_stopped(&mut s);
    let note = s.read32(RECORD + 8);
    assert_eq!(note >> 16, 0x4e07, "missing retained note");
    assert_eq!(note as u8, !((note >> 8) as u8), "partial retained note");
    assert_eq!((note >> 12) & 7, 3, "missing deadline cause");
    const MESSAGE: &str = "fault: supervisor deadline missed";
    match (context, mask) {
        (None | Some(Fault::ThreadStall), Some(0)) => fault_log_should_contain(&s, &[MESSAGE]),
        (None | Some(Fault::SectionStall), Some(0x10)) => {
            assert!(
                !s.log_contains(MESSAGE),
                "RTT re-entry during a critical section"
            );
        }
        _ => panic!("unexpected deadline interrupt mask {mask:?}"),
    }
    s.reset_should_have_been_requested("no reset after the stop");
}

/// Neither the tick nor the deadline interrupt arrives: the supervisor
/// sleeps forever and only the gate acts.
#[test]
fn lost_timer_interrupts_close_the_hardware_gate() {
    let (mut s, mut d) = prepare_fault();
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    let lost = s.now_us() as i64;
    s.write32(TIM4 + 0x0C, 0x0);
    wait_for_timer_expiry(&mut s, 50, "clock did not stop within 50 ms");
    let stopped = s.b.fan.borrow().last_stop_us as i64;
    assert!(
        (0..=50_000).contains(&(stopped - lost)),
        "clock did not stop within 50 ms"
    );
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    assert_eq!(d.stats(&s).gate_stops, 1, "hardware gate stop count");
    assert!(
        timer_enabled(&s),
        "something other than the gate stopped the timer"
    );
    clock_stays_stopped(&mut s);
    s.reset_should_have_been_requested("the watchdog did not end the hang");
}

/// The supervisor spins at its own priority with interrupts enabled (e.g.
/// a log call that never returns).
#[test]
fn stalled_supervisor_is_preempted_by_the_deadline_interrupt() {
    let (mut s, mut d) = prepare_fault();
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    inject_fault(&mut s, Fault::SupervisorStall);
    wait_for_timer_expiry(
        &mut s,
        200,
        "clock did not stop after the supervisor stalled",
    );
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    s.run(10);
    d.stats(&s);
    assert!(
        !tim5_enabled_at(&d.log, u64::MAX),
        "the interrupt path did not stop the timer"
    );
    clock_stays_stopped(&mut s);
    fault_log_should_contain(&s, &["fault: supervisor deadline missed"]);
    s.reset_should_have_been_requested("no reset after the stop");
}

/// Critical sections raise BASEPRI to priority 1 (0x10). Any other line
/// left at priority 0 could run its handler inside a critical section and
/// corrupt what the section protects.
#[test]
fn only_the_supervisor_deadline_is_above_the_critical_section_mask() {
    let (mut s, mut d) = prepare_fault();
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
                assert_eq!(
                    priority, 0,
                    "the supervisor deadline is not above the critical-section mask"
                );
            } else {
                assert!(
                    priority >= 0x10,
                    "interrupt line {line} is above the critical-section mask"
                );
            }
        }
    }
}

/// Thread-mode code enters a critical section and never leaves it. The
/// supervisor, its tick and the time base are all held off; the deadline
/// interrupt is above the mask, so the fault stop still runs.
#[test]
fn supervisor_starved_by_a_critical_section_is_stopped_by_the_deadline_interrupt() {
    let (mut s, mut d) = prepare_fault();
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    inject_fault(&mut s, Fault::SectionStall);
    wait_for_timer_expiry(&mut s, 200, "clock did not stop inside a critical section");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    s.run(10);
    d.stats(&s);
    assert!(
        !tim5_enabled_at(&d.log, u64::MAX),
        "the interrupt path did not stop the timer inside a critical section"
    );
    clock_stays_stopped(&mut s);
    s.reset_should_have_been_requested("no reset after the stop");
}

/// Every interrupt is masked (PRIMASK) and the CPU spins: no handler can
/// run, the gate alone removes the fan clock.
#[test]
fn masked_interrupts_close_the_hardware_gate() {
    let (mut s, mut d) = prepare_fault();
    running_fan_with_an_armed_deadline(&mut s, &mut d);
    inject_fault(&mut s, Fault::MaskedStall);
    wait_for_timer_expiry(&mut s, 200, "clock did not stop with interrupts masked");
    clock_stopped_within_the_deadline_of_the_last_feed(&s, &mut d);
    assert_eq!(d.stats(&s).gate_stops, 1, "hardware gate stop count");
    assert!(
        timer_enabled(&s),
        "something other than the gate stopped the timer"
    );
    clock_stays_stopped(&mut s);
    s.reset_should_have_been_requested("the watchdog did not end the hang");
}
