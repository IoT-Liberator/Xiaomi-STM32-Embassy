//! The 3H's boot-attempt record in the last SRAM words, and the hand-back to the loader
//! after three unhealthy starts.
//!
//! The host stays silent to exercise local operation and attempt qualification.

mod harness;
use harness::{
    image::slot_without_host,
    profile::hz,
    sim::{MiioLink, SlotSim},
};

const DEMAND_HZ: u32 = hz::LOWEST;
// RECORD_ADDR from mcu/boards/purifier-boards/src/boot/retained_state/ram.rs, MAGIC and LIMIT
// from mcu/crates/purifier-core/src/boot.rs.
const RECORD: u32 = 0x2003_FFF0;
const ZERO: u32 = 0xB07A_00FF;
const ONE: u32 = 0xB07A_01FE;
const TWO: u32 = 0xB07A_02FD;
const THREE: u32 = 0xB07A_03FC;

fn record_should_be(s: &SlotSim, word: u32) {
    assert_eq!(s.read32(RECORD), word, "wrong record word");
}

fn wait_for_healthy_record(s: &mut SlotSim) {
    for _ in (0..5000).step_by(50) {
        if s.read32(RECORD) == ZERO {
            return;
        }
        s.run(50);
    }
    panic!("healthy mark missing");
}

fn loader_pc_should_be_stopped(s: &SlotSim) {
    assert_eq!(s.pc(), 0x0800_010C, "loader did not regain control");
}

#[test]
fn a_fresh_start_counts_one_attempt_and_marks_it_healthy() {
    let mut s = slot_without_host();
    s.run(500);
    record_should_be(&s, ONE);
    s.run(2000);
    record_should_be(&s, ONE);
    wait_for_healthy_record(&mut s);
    s.wait_for_clock(DEMAND_HZ, 3000)
        .expect("fan did not start");
}

#[test]
fn an_earlier_unhealthy_attempt_is_counted() {
    let mut s = slot_without_host();
    s.write32(RECORD, TWO);
    s.run(500);
    record_should_be(&s, THREE);
    wait_for_healthy_record(&mut s);
}

#[test]
fn the_healthy_slot_keeps_running_with_no_host() {
    let mut s = slot_without_host();
    wait_for_healthy_record(&mut s);
    s.wait_for_clock(DEMAND_HZ, 3000)
        .expect("fan did not start without the host");
    s.run(61_000);
    record_should_be(&s, ZERO);
    assert_eq!(s.clock(), DEMAND_HZ);
    assert!(s.b.reset_log.is_empty(), "silence triggered a reset");
}

#[test]
fn a_damaged_record_is_a_fresh_start() {
    let mut s = slot_without_host();
    s.write32(RECORD, 0xB07A_0300);
    s.run(500);
    record_should_be(&s, ONE);
    s.wait_for_clock(DEMAND_HZ, 3000)
        .expect("fan did not start");
}

#[test]
fn after_three_unhealthy_attempts_control_returns_to_the_loader() {
    let mut s = slot_without_host();
    s.write32(RECORD, THREE);
    s.preset_stock_handoff();
    s.install_loader_epilogue();
    // The loader's SysTick handler: bx lr, at vector 15 of its table.
    s.b.mcu.load(&0x4770u16.to_le_bytes(), 0x0800_0120);
    s.b.mcu.load(&0x0800_0121u32.to_le_bytes(), 0x0800_003C);
    s.run(200);
    loader_pc_should_be_stopped(&s);
    assert_eq!(s.read32(0xE000_ED08), 0x0800_0000);
    assert_eq!(s.read32(0xE000_E010) & 7, 7);
    assert_eq!(s.b.mcu.cpu.regs.primask, 0);
    assert_eq!(s.b.mcu.cpu.regs.r[13], 0x2000_1000);
    record_should_be(&s, ZERO);
    assert_eq!(s.clock(), 0);
    assert_eq!(s.read32(0x4001_100C) & 0x2000, 0x2000);
    s.run(3500);
    record_should_be(&s, ZERO);
    loader_pc_should_be_stopped(&s);
}
