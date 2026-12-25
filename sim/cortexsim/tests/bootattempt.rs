//! The record of failed starts in the backup registers and the way back to the loader
//! after three of them.
//!
//! The machine starts without a host on the link; a step brings it up.

mod common;
use common::*;

const DEMAND_HZ: u32 = hz::AUTO;
// MAGIC and LIMIT from mcu/crates/purifier-core/src/boot.rs.
const ZERO: u32 = 0xB07A_00FF;
const ONE: u32 = 0xB07A_01FE;
const TWO: u32 = 0xB07A_02FD;
const THREE: u32 = 0xB07A_03FC;

fn record_should_be(s: &Sim, word: u32) {
    assert_eq!(s.record(), word, "bootattempt: wrong record word");
}

fn wait_for_healthy_record(s: &mut Sim) {
    for _ in (0..5000).step_by(50) {
        if s.record() == ZERO {
            return;
        }
        s.host_run(50);
    }
    panic!("bootattempt: healthy mark missing");
}

/// The ESP32 starts answering from now on.
fn host_comes_up(s: &mut Sim) {
    s.host_start();
    let now = s.host_now();
    s.host_wait_line("get_down", 4000, Some(now)).unwrap();
}

#[test]
fn a_fresh_start_counts_one_attempt_and_marks_it_healthy() {
    let Some(mut s) = prepare() else { return };
    s.run_ms(500);
    record_should_be(&s, ONE);
    s.run_ms(2000);
    record_should_be(&s, ONE);
    // Supervisor progress alone is not enough: the host has not answered yet.
    s.run_ms(2000);
    record_should_be(&s, ONE);
    host_comes_up(&mut s);
    wait_for_healthy_record(&mut s);
    s.wait_for_clock(DEMAND_HZ, 3000).expect("bootattempt: fan did not start");
}

#[test]
fn an_earlier_unhealthy_attempt_is_counted() {
    let Some(mut s) = prepare() else { return };
    s.set_record(TWO);
    s.run_ms(500);
    record_should_be(&s, THREE);
    host_comes_up(&mut s);
    wait_for_healthy_record(&mut s);
}

/// healthy.rs HOST_ANSWER_BOUND (60 s): no MIIO exchange, so the attempt
/// is never cleared and the MCU stops the fan and resets.
#[test]
fn without_an_answer_from_the_host_the_boot_stays_counted_and_resets() {
    let Some(mut s) = prepare() else { return };
    s.run_ms(59_000);
    record_should_be(&s, ONE);
    s.run_ms(1500);
    record_should_be(&s, ONE);
    s.reset_should_have_been_requested("bootattempt: no reset without an answer from the host");
}

#[test]
fn a_damaged_record_is_a_fresh_start() {
    let Some(mut s) = prepare() else { return };
    s.set_record(0xB07A_0300);
    s.run_ms(500);
    record_should_be(&s, ONE);
    s.wait_for_clock(DEMAND_HZ, 3000).expect("bootattempt: fan did not start");
}

/// The loader asks for a file when its flag is set, and only a reset leads to it.
#[test]
fn after_three_unhealthy_attempts_control_returns_to_the_loader() {
    let Some(mut s) = prepare() else { return };
    s.set_record(THREE);
    s.write8(0x0800_8000, 0);
    s.preset_stock_handoff();
    s.install_loader_epilogue();
    s.run_ms(1500);
    s.reset_should_have_been_requested("bootattempt: no way back to the loader");
    assert_eq!(s.read8(0x0800_8000), 1, "bootattempt: the loader's flag");
    record_should_be(&s, ZERO);
    assert_eq!((s.clock(), s.episodes()), (0, 0));
}
