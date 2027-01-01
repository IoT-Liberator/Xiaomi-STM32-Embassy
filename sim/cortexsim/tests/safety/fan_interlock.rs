//! The motor safety scenarios, with the fan of a 3H on a bench.
//! The host answers so the scenarios can also check observed contact and stall state.
//!
//! A healthy start waits up to 3000 ms for the first clock. The firmware reads the
//! whole 8 KiB EEPROM twice before it runs the motor; at the
//! configured 100 kHz that read-out takes about 1.9 s.

use crate::harness::{
    image::slot_with_clean_air,
    profile::{hz, FIRST_START_MS},
    sim::{MiioLink, Sim},
};

const DEBOUNCE_MS: u64 = 50;
const GRACE_MS: u64 = 5000;
const WINDOW_MS: u64 = 2000;
const BACKOFF_MS: u64 = 10_000;
/// From the first start to the latch: three runs and the pauses between them.
const LATCH_MS: u64 = 3 * (GRACE_MS + WINDOW_MS) + MAX_RETRIES * BACKOFF_MS;
const MAX_RETRIES: u64 = 2;
const DEMAND_HZ: u32 = hz::LOWEST;

fn start_healthy_fan(s: &mut Sim) {
    let t = s
        .wait_for_clock(DEMAND_HZ, FIRST_START_MS)
        .expect("clock did not reach the demand");
    eprintln!("first clock after {t} ms");
    s.run(300);
}

fn assert_first_stall_stops(s: &mut Sim) {
    s.wait_for_clock(DEMAND_HZ, FIRST_START_MS + BACKOFF_MS)
        .unwrap();
    s.wait_for_clock(0, GRACE_MS + WINDOW_MS + 100)
        .expect("stalled clock did not stop");
    let longest = s.b.fan.borrow().longest_run_us;
    assert!(
        longest <= (GRACE_MS + WINDOW_MS) * 1000 + 50_000,
        "longest run {longest} us"
    );
}

pub fn fan_starts_with_door_closed() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    let before = s.pulses();
    s.run(300);
    assert!(s.pulses() > before);
    assert_auxiliary_output_unused(&s);
}

pub fn an_open_door_stops_the_fan_clock_within_50_ms() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    let episodes = s.episodes();
    let pressed = s.now_us();
    s.b.set_guard(true);
    s.run(50);
    assert_eq!(s.clock(), 0, "clock still running after door open");
    let elapsed = s.b.fan.borrow().last_stop_us - pressed;
    eprintln!("door reaction: {elapsed} us");
    assert!(elapsed <= 50_000);
    assert_eq!(s.episodes(), episodes);
    // EXTI and the timer interlock can stop the clock even if the
    // supervisor ignores the contact. Check its observation as well.
    s.establish();
    assert_eq!(s.get(15, 5), "true", "supervisor missed the open door");
    assert_auxiliary_output_unused(&s);
}

pub fn the_fan_never_starts_with_the_door_open_at_boot() {
    let mut s = slot_with_clean_air();
    s.b.set_guard(true);
    s.run(5000);
    assert_eq!(s.episodes(), 0);
    assert_auxiliary_output_unused(&s);
}

pub fn a_closed_door_restarts_the_fan_only_after_the_debounce_and_rate_limit() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    s.b.set_guard(true);
    s.wait_for_clock(0, 1000).unwrap();
    let before = s.episodes();
    s.b.set_guard(false);
    s.run(DEBOUNCE_MS - 1);
    assert_eq!(s.episodes(), before);
    assert_eq!(s.clock(), 0);
    s.wait_for_clock(DEMAND_HZ, 1000).unwrap();
    assert_auxiliary_output_unused(&s);
}

/// The 3H reports OFF for a sustained opening and stays off after closure.
/// A stopped timer alone would also be consistent with a temporary inhibit.
pub fn a_sustained_opening_switches_off_a_running_unit_until_a_new_command() {
    let mut s = slot_with_clean_air();
    {
        let mut particles = s.b.pms.borrow_mut();
        particles.header = 0x44;
        particles.pm25 = 74;
    }
    s.run(8_000);
    assert_eq!(s.set(2, 2, "true"), 0);
    s.run(18_000);
    assert_eq!(s.get(2, 2), "true");
    assert_eq!(s.get(3, 6), "74");
    assert!(s.clock() > 0);
    s.b.set_guard(true);
    s.run(1_500);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.get(2, 2), "false", "opening did not cancel power");
    assert_eq!(s.set(2, 2, "true"), 1, "power accepted behind an open door");
    let before = s.episodes();
    s.b.set_guard(false);
    s.run(2_000);
    assert_eq!(s.episodes(), before, "closure revived the old request");
    assert_eq!(s.clock(), 0);
    assert_eq!(s.get(2, 2), "false");
    assert_eq!(s.b.ee.borrow().peek(crate::harness::image::POWER_WORD), 0);
    assert_eq!(s.set(2, 2, "true"), 0);
    s.run(2_000);
    assert!(s.clock() > 0, "fresh ON refused");
}

pub fn a_confirmed_open_door_refuses_power_even_if_already_off() {
    let mut s = slot_with_clean_air();
    s.run(8_000);
    assert_eq!(s.set(2, 2, "false"), 0);
    s.run(1_000);
    s.b.set_guard(true);
    s.run(1_500);
    let before = s.episodes();
    assert_eq!(s.set(2, 2, "true"), 1, "power accepted behind an open door");
    assert_eq!(s.get(2, 2), "false");
    s.b.set_guard(false);
    s.run(2_000);
    assert_eq!(s.episodes(), before);
    assert_eq!(s.get(2, 2), "false");
}

pub fn a_lasting_stall_stops_the_motor_which_retries_twice_and_then_latches() {
    let mut s = slot_with_clean_air();
    s.b.set_stalled(true);
    for attempt in 0..3 {
        assert_first_stall_stops(&mut s);
        if attempt < MAX_RETRIES {
            s.run(100);
        }
    }
    assert_eq!(s.episodes(), 3);
    s.run(BACKOFF_MS + 5_000);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), 3);
    assert!(s.log_contains("stall=2"), "log: {:?}", s.log());
    assert_auxiliary_output_unused(&s);
}

pub fn latch_survives_the_fault_going_away() {
    let mut s = slot_with_clean_air();
    s.b.set_stalled(true);
    s.run(FIRST_START_MS + LATCH_MS + 1_000);
    assert_eq!(s.episodes(), 3);
    s.b.set_stalled(false);
    s.run(BACKOFF_MS + 5_000);
    assert_eq!(s.episodes(), 3);
    assert_eq!(s.clock(), 0);
    assert_auxiliary_output_unused(&s);
}

pub fn the_motor_recovers_from_a_transient_stall() {
    let mut s = slot_with_clean_air();
    s.b.set_stalled(true);
    assert_first_stall_stops(&mut s);
    s.b.set_stalled(false);
    s.wait_for_clock(DEMAND_HZ, BACKOFF_MS + 500).unwrap();
    s.run(15_000);
    assert_eq!(s.clock(), DEMAND_HZ);
    assert_eq!(s.episodes(), 2);
    assert_auxiliary_output_unused(&s);
}

pub fn healthy_fan_runs_for_30_s_without_a_stop() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    s.run(30_000);
    assert_eq!(s.episodes(), 1, "unexpected run episodes");
    assert_eq!(s.clock(), DEMAND_HZ);
    assert_auxiliary_output_unused(&s);
}

pub fn an_open_door_is_caught_by_the_poll_without_an_edge_interrupt() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    // NVIC_ICER0 bit 10 = EXTI4 (the door line).
    s.write32(0xE000_E180, 0x400);
    assert_eq!(s.read32(0xE000_E100) & 0x400, 0, "EXTI4 still enabled");
    assert_ne!(
        s.read32(0x4001_3C00) & 0x10,
        0,
        "door interrupt line masked"
    );
    let before = s.episodes();
    let opened = s.now_us();
    s.b.set_guard(true);
    s.run(50);
    assert_eq!(s.clock(), 0);
    let elapsed = s.b.fan.borrow().last_stop_us - opened;
    eprintln!("poll-path door reaction: {elapsed} us");
    assert!(elapsed <= 50_000, "poll path took {elapsed} us");
    assert_eq!(s.read32(0xE000_E100) & 0x400, 0);
    assert_ne!(
        s.read32(0xE000_E200) & 0x400,
        0,
        "the door edge never reached the NVIC"
    );
    assert_eq!(s.episodes(), before);
    assert_auxiliary_output_unused(&s);
}

pub fn the_fan_stays_stopped_when_the_door_opens_during_backoff_or_latch() {
    let mut s = slot_with_clean_air();
    s.b.set_stalled(true);
    assert_first_stall_stops(&mut s);
    s.b.set_guard(true);
    s.run(BACKOFF_MS + 1000);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), 1);
    s.b.set_guard(false);
    assert_first_stall_stops(&mut s);
    assert_first_stall_stops(&mut s);
    assert_eq!(s.episodes(), 3);
    s.b.set_guard(true);
    s.run(100);
    s.b.set_guard(false);
    s.run(BACKOFF_MS + 5_000);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.episodes(), 3);
    assert_auxiliary_output_unused(&s);
}

pub fn the_motor_stops_and_retries_after_a_stall_in_healthy_running() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    let p0 = s.pulses();
    s.run(5000);
    assert!(s.pulses() > p0);
    assert_eq!(s.episodes(), 1);
    let stimulus = s.now_us();
    s.b.set_stalled(true);
    s.wait_for_clock(0, WINDOW_MS + 100)
        .expect("healthy fan did not stop after stall");
    let elapsed = s.b.fan.borrow().last_stop_us - stimulus;
    eprintln!("healthy-to-stall reaction: {elapsed} us");
    assert!(elapsed <= (WINDOW_MS + 100) * 1000);
    s.run(LATCH_MS);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_eq!(s.clock(), 0);
    s.run(BACKOFF_MS + 5_000);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_auxiliary_output_unused(&s);
}

pub fn noise_pulses_while_stopped_do_not_start_or_unlatch_the_motor() {
    let mut s = slot_with_clean_air();
    s.b.set_stalled(true);
    s.run(FIRST_START_MS + LATCH_MS + 1_000);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_eq!(s.clock(), 0);
    s.b.pulse_fg(50);
    s.run(BACKOFF_MS + 5_000);
    assert_eq!(s.episodes(), 1 + MAX_RETRIES);
    assert_eq!(s.clock(), 0);
    assert_auxiliary_output_unused(&s);
}

pub fn the_line_of_an_unknown_brake_is_never_driven() {
    let mut s = slot_with_clean_air();
    start_healthy_fan(&mut s);
    s.b.set_guard(true);
    s.wait_for_clock(0, 1000).unwrap();
    s.b.set_guard(false);
    s.wait_for_clock(DEMAND_HZ, 1000).unwrap();
    assert_auxiliary_output_unused(&s);
}

fn assert_auxiliary_output_unused(s: &Sim) {
    let fan = s.b.fan.borrow();
    assert_eq!(fan.brake_edges, 0, "unqualified PC2 changed level");
    assert_eq!(fan.brake_order_violations, 0, "drive/brake order violation");
    assert_eq!((s.read32(0x4002_0800) >> 4) & 3, 0, "PC2 is configured");
}
