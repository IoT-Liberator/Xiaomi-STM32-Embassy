//! The motor safety scenarios, with the fan of a 3H on a bench.
//! The host answers: without it the firmware gives up after a minute.
//!
//! A healthy start waits up to 3000 ms for the first clock. The firmware reads the
//! whole 8 KiB EEPROM twice before it runs the motor; at the
//! configured 100 kHz that read-out takes about 1.9 s.

mod common;
use common::*;

const DEBOUNCE_MS: u64 = 50;
const GRACE_MS: u64 = 5000;
const WINDOW_MS: u64 = 2000;
const BACKOFF_MS: u64 = 10_000;
/// From the first start to the latch: three runs and the pauses between them.
const LATCH_MS: u64 = 3 * (GRACE_MS + WINDOW_MS) + MAX_RETRIES * BACKOFF_MS;
const MAX_RETRIES: u64 = 2;
const DEMAND_HZ: u32 = hz::AUTO;


fn start_healthy_fan(s: &mut Sim) {
    let t = s.wait_for_clock(DEMAND_HZ, FIRST_START_MS).expect("clock did not reach the demand");
    eprintln!("first clock after {t} ms");
    s.run_ms(300);
}

fn assert_first_stall_stops(s: &mut Sim) {
    s.wait_for_clock(DEMAND_HZ, FIRST_START_MS + BACKOFF_MS).unwrap();
    s.wait_for_clock(0, GRACE_MS + WINDOW_MS + 100).expect("S2: stalled clock did not stop");
    let longest = s.b.fan.borrow().longest_run_us;
    assert!(longest <= (GRACE_MS + WINDOW_MS) * 1000 + 50_000, "longest run {longest} us");
}

#[test]
fn fan_starts_with_door_closed() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    let before = s.pulses();
    s.run_ms(300);
    assert!(s.pulses() > before);
}

#[test]
fn s1_door_open_stops_the_clock_within_50_ms() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    let episodes = s.episodes();
    let pressed = s.now_us();
    s.b.set_door(true);
    s.run_ms(50);
    assert_eq!(s.clock(), 0, "S1: clock still running after door open");
    let elapsed = s.b.fan.borrow().last_stop_us - pressed;
    eprintln!("door reaction: {elapsed} us");
    assert!(elapsed <= 50_000);
    assert_eq!(s.episodes(), episodes);
}

#[test]
fn s1_door_open_at_boot_never_starts() {
    let Some(mut s) = prepare_link() else { return };
    s.b.set_door(true);
    s.run_ms(5000);
    assert_eq!(s.episodes(), 0);
}

#[test]
fn s1_closing_restarts_only_after_the_debounce_and_rate_limit() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    s.b.set_door(true);
    s.wait_for_clock(0, 1000).unwrap();
    let before = s.episodes();
    s.b.set_door(false);
    s.run_ms(DEBOUNCE_MS - 1);
    assert_eq!(s.episodes(), before);
    assert_eq!(s.clock(), 0);
    s.wait_for_clock(DEMAND_HZ, 1000).unwrap();
}

#[test]
fn s2_stall_stops_retries_are_bounded_then_latches() {
    let Some(mut s) = prepare_link() else { return };
    s.b.set_stalled(true);
    for attempt in 0..3 {
        assert_first_stall_stops(&mut s);
        if attempt < MAX_RETRIES {
            s.run_ms(100);
        }
    }
    assert_eq!(s.episodes(), 3);
    s.run_ms(BACKOFF_MS + 5_000);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), 3);
    assert!(s.log_contains("stall=2"), "log: {:?}", s.log());
}

#[test]
fn s2_latch_survives_the_fault_going_away() {
    let Some(mut s) = prepare_link() else { return };
    s.b.set_stalled(true);
    s.run_ms(FIRST_START_MS + LATCH_MS + 1_000);
    assert_eq!(s.episodes(), 3);
    s.b.set_stalled(false);
    s.run_ms(BACKOFF_MS + 5_000);
    assert_eq!(s.episodes(), 3);
    assert_eq!(s.clock(), 0);
}

#[test]
fn s2_recovers_from_a_transient_stall() {
    let Some(mut s) = prepare_link() else { return };
    s.b.set_stalled(true);
    assert_first_stall_stops(&mut s);
    s.b.set_stalled(false);
    s.wait_for_clock(DEMAND_HZ, BACKOFF_MS + 500).unwrap();
    s.run_ms(15_000);
    assert_eq!(s.clock(), DEMAND_HZ);
    assert_eq!(s.episodes(), 2);
}

#[test]
fn healthy_fan_runs_for_30_s_without_a_stop() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    s.run_ms(30_000);
    assert_eq!(s.episodes(), 1, "healthy: unexpected run episodes");
    assert_eq!(s.clock(), DEMAND_HZ);
}

#[test]
fn s1_door_open_is_caught_by_the_poll_without_an_edge_interrupt() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    // NVIC_ICER0 bit 10 = EXTI4 (the door line).
    s.write32(0xE000_E180, 0x400);
    assert_eq!(s.read32(0xE000_E100) & 0x400, 0, "EXTI4 still enabled");
    // Each 5 ms pass masks the line (EXTI_IMR bit 4) for about 11 us while it re-arms its wait. An edge in
    // that gap leaves nothing pending, so open the door outside it.
    let mut waited = 0;
    while s.read32(0x4001_3C00) & 0x10 == 0 {
        assert!(waited < 1000, "the door line stayed masked for 1 ms");
        let next = s.b.mcu.ns() + 1000;
        s.b.run_until_ns(next);
        waited += 1;
    }
    let before = s.episodes();
    let opened = s.now_us();
    s.b.set_door(true);
    s.run_ms(50);
    assert_eq!(s.clock(), 0);
    let elapsed = s.b.fan.borrow().last_stop_us - opened;
    eprintln!("poll-path door reaction: {elapsed} us");
    assert!(elapsed <= 50_000, "S1: poll path took {elapsed} us");
    assert_eq!(s.read32(0xE000_E100) & 0x400, 0);
    assert_ne!(s.read32(0xE000_E200) & 0x400, 0, "the door edge never reached the NVIC");
    assert_eq!(s.episodes(), before);
}

#[test]
fn s1_door_open_during_backoff_and_latch_stays_stopped() {
    let Some(mut s) = prepare_link() else { return };
    s.b.set_stalled(true);
    assert_first_stall_stops(&mut s);
    s.b.set_door(true);
    s.run_ms(BACKOFF_MS + 1000);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), 1);
    s.b.set_door(false);
    assert_first_stall_stops(&mut s);
    assert_first_stall_stops(&mut s);
    assert_eq!(s.episodes(), 3);
    s.b.set_door(true);
    s.run_ms(100);
    s.b.set_door(false);
    s.run_ms(BACKOFF_MS + 5_000);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), 3);
}

#[test]
fn s2_stall_after_verified_healthy_running_stops_and_retries() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    let p0 = s.pulses();
    s.run_ms(5000);
    assert!(s.pulses() > p0);
    assert_eq!(s.episodes(), 1);
    let stimulus = s.now_us();
    s.b.set_stalled(true);
    s.wait_for_clock(0, WINDOW_MS + 100).expect("S2: healthy fan did not stop after stall");
    let elapsed = s.b.fan.borrow().last_stop_us - stimulus;
    eprintln!("healthy-to-stall reaction: {elapsed} us");
    assert!(elapsed <= (WINDOW_MS + 100) * 1000);
    s.run_ms(LATCH_MS);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_eq!(s.clock(), 0);
    s.run_ms(BACKOFF_MS + 5_000);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
}

#[test]
fn s2_noise_pulses_while_stopped_do_not_start_or_unlatch_the_motor() {
    let Some(mut s) = prepare_link() else { return };
    s.b.set_stalled(true);
    s.run_ms(FIRST_START_MS + LATCH_MS + 1_000);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_eq!(s.clock(), 0);
    s.b.pulse_fg(50);
    s.run_ms(BACKOFF_MS + 5_000);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_eq!(s.clock(), 0);
}

#[test]
fn s1_the_line_of_an_unknown_brake_is_never_driven() {
    let Some(mut s) = prepare_link() else { return };
    start_healthy_fan(&mut s);
    s.b.set_door(true);
    s.wait_for_clock(0, 1000).unwrap();
    s.b.set_door(false);
    s.wait_for_clock(DEMAND_HZ, 1000).unwrap();
    assert_eq!(s.b.fan.borrow().brake_edges, 0);
    assert_eq!((s.read32(0x4002_0800) >> 4) & 3, 0, "S1: PC2 is configured");
}
