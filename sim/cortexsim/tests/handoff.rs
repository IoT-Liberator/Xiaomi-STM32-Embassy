//! The 3H starts from the state that the stock bootloader leaves behind.

mod harness;
use harness::{
    image::slot_without_host,
    profile::hz,
    sim::{MiioLink, SlotSim},
};

const DEMAND_HZ: u32 = hz::LOWEST;
/// Interrupt line 5 (RCC): no handler in this firmware, never enabled by
/// it; it stands for any line a previous stage left enabled.
const UNUSED_LINE: u32 = 0x0000_0020;
const DMA_LINES: [u16; 4] = [15, 57, 58, 70];

fn unused_line_should_be_disabled(s: &SlotSim) {
    assert_eq!(
        s.read32(0xE000_E100) & UNUSED_LINE,
        0,
        "a left-over interrupt line is still enabled"
    );
}

/// Model a loader that used only subpriorities and left BASEPRI raised.
/// CortexSim models the AIRCR value, but not its subpriority arbitration.
#[test]
fn the_firmware_owns_the_priority_group_and_the_interrupt_mask() {
    const AIRCR: u32 = 0xe000_ed0c;
    let mut s = slot_without_host();
    s.preset_stock_handoff();
    s.write32(AIRCR, 0x05fa_0700);
    s.b.mcu.cpu.regs.basepri = 0x10;
    assert_eq!(s.read32(AIRCR) & 0x700, 0x700);
    s.run(50);
    assert_eq!(
        s.read32(AIRCR) & 0x700,
        0,
        "inherited IRQ priority grouping"
    );
    s.wait_for_clock(DEMAND_HZ, 3000)
        .expect("inherited BASEPRI blocked the supervisor");
}

#[test]
fn firmware_starts_normally_from_the_stock_hand_off_state() {
    let mut s = slot_without_host();
    s.preset_stock_handoff();
    s.run(1);
    s.write32(0xE000_E200, UNUSED_LINE);
    s.wait_for_clock(DEMAND_HZ, 3000)
        .expect("fan did not start");
    s.run(300);
    assert_eq!(s.clock(), DEMAND_HZ, "fan did not keep running");
    unused_line_should_be_disabled(&s);
}

#[test]
fn a_request_arriving_around_the_hand_off_never_reaches_a_run_time_handler() {
    let mut s = slot_without_host();
    s.preset_stock_handoff();
    s.install_loader_epilogue();
    s.step();
    s.step();
    s.irq_line(5, true);
    for l in DMA_LINES {
        s.irq_line(l, true);
    }
    // An exception entry is part of the step that precedes it, so the loader
    // is reached in three steps: one loader instruction (the entry follows it) and the
    // stub's two.
    for _ in 0..3 {
        s.step();
    }
    assert_eq!(
        s.b.mcu.cpu.regs.primask, 1,
        "the start-up table did not mask interrupts"
    );
    assert_eq!(
        s.b.mcu.cpu.ipsr & 0x1FF,
        0,
        "still inside an exception handler"
    );
    // On the device the clean-up's peripheral reset removes the DMA
    // requests; here the test drives the lines. Line 5 stays asserted.
    for l in DMA_LINES {
        s.irq_line(l, false);
    }
    s.wait_for_clock(DEMAND_HZ, 3000)
        .expect("fan did not start after a request around the hand-off");
    s.run(300);
    assert_eq!(s.clock(), DEMAND_HZ, "fan did not keep running");
    unused_line_should_be_disabled(&s);
}

#[test]
fn hand_off_preset_is_visible_before_the_first_instruction() {
    let mut s = slot_without_host();
    s.preset_stock_handoff();
    assert_eq!(
        s.read32(0xE000_E100) & 0x0000_8020,
        0x0000_8020,
        "preset interrupt enables not visible"
    );
    assert_eq!(
        s.read32(0xE000_E104) & 0x0600_0000,
        0x0600_0000,
        "preset interrupt enables not visible"
    );
}
