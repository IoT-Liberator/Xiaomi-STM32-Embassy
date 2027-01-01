//! Cortex-M0 boot, retained motor latch and `SysTick` cutoff. The observed
//! application starts 8 KiB into flash. The preceding region is outside the
//! available images. No unverified loader markers are written. See segments.x
//! and sim/cortexsim/tests/segmented/ for the layout and interrupted-loop tests.
//! The timer-gated equivalent is in boards/purifier-boards/src/drivers/deadline.rs.
use super::BOARD;
use super::registers::{RCC, read, update, write};
use purifier_core::boot::{tagged, untagged};

include!(concat!(env!("OUT_DIR"), "/startup.rs"));

const SYSTICK: u32 = 0xe000_e010;
const WATCHDOG: u32 = 0x4000_3000;
unsafe extern "C" {
    static APP_BASE: u8;
    static PROGRAM_BYTES: u8;
    static mut _ram_vectors: u32;
}

fn application_base() -> u32 {
    core::ptr::addr_of!(APP_BASE) as u32
}

core::arch::global_asm!(
    ".section .irq_vectors,\"a\",%progbits",
    ".rept {irqs}",
    ".word HardFault",
    ".endr",
    ".section .text.reset,\"ax\",%progbits",
    ".global reset",
    ".type reset,%function",
    ".thumb_func",
    "reset:",
    "cpsid i",
    "ldr r0, =_stack_start",
    "msr msp, r0",
    "ldr r0, ={run}",
    "bx r0",
    ".ltorg",
    irqs = const EXTERNAL_IRQS,
    run = sym super::run,
);

pub fn route_vectors() {
    write(SYSTICK, 0);
    write(0xe000_e180, u32::MAX); // NVIC_ICER
    write(0xe000_e280, u32::MAX); // NVIC_ICPR
    write(0xe000_ed04, (1 << 25) | (1 << 27)); // Clear SysTick and PendSV.
    let sram = core::ptr::addr_of_mut!(_ram_vectors) as u32;
    for i in 0..VECTOR_WORDS {
        write(sram + i * 4, read(application_base() + i * 4));
    }
    update(RCC + 0x18, 0, 1); // SYSCFG clock
    update(0x4001_0000, 3, 3); // MEM_MODE = SRAM
    // SAFETY: the complete table is in SRAM and interrupts remain masked.
    unsafe { core::arch::asm!("dsb", "isb", options(nostack)) }
}

// A single aligned store updates the checked word between the DMA ring and
// the stack. The loader's use of SRAM still needs physical qualification.
unsafe extern "C" {
    static mut _motor_latch: u32;
}
const LATCH_TAG: u16 = u16::from_be_bytes(*b"FG");

pub fn save_motor_latch(latched: bool) {
    // Only the foreground motor owner updates this linker-reserved SRAM word.
    write(
        core::ptr::addr_of_mut!(_motor_latch) as u32,
        tagged(LATCH_TAG, u8::from(latched)),
    );
}

/// The independent watchdog can fire before a stall is recorded. Inhibit
/// on that reset even if a stale power-on flag is present. A cold start
/// ignores SRAM. A warm start needs an intact record to allow remote ON.
pub fn restore_motor_latch() -> (bool, u8) {
    const CSR: u32 = RCC + 0x24;
    const CLEAR_RESET_FLAGS: u32 = 1 << 24;
    const INDEPENDENT_WATCHDOG: u32 = 1 << 29;
    let flags = read(CSR);
    let latched = flags & INDEPENDENT_WATCHDOG != 0
        || (flags & POWER_ON == 0
            && untagged(LATCH_TAG, read(core::ptr::addr_of!(_motor_latch) as u32)) != Some(0));
    // Record the decision before consuming the reset cause.
    save_motor_latch(latched);
    write(CSR, flags | CLEAR_RESET_FLAGS);
    const SOFTWARE_RESET: u32 = 1 << 28;
    let cause = if flags & INDEPENDENT_WATCHDOG != 0 {
        3
    } else if flags & SOFTWARE_RESET != 0 {
        1
    } else {
        0
    };
    (latched, cause)
}

/// SysTick expires 20 ms after the last complete pass. Its vector uses
/// the same stack-independent stop as HardFault. The independent watchdog
/// resets a hung processor even if interrupts are masked.
pub fn arm() {
    write(WATCHDOG, 0xcccc);
    write(WATCHDOG, 0x5555);
    write(WATCHDOG + 4, BOARD.clocks.watchdog(200).pr);
    write(WATCHDOG + 8, BOARD.clocks.watchdog(200).rlr);
    while read(WATCHDOG + 12) & 3 != 0 {}
    write(
        SYSTICK + 4,
        BOARD
            .clocks
            .systick(purifier_core::deadline::SUPERVISOR_DEADLINE_MS),
    );
    feed();
    write(SYSTICK, 7);
    // SAFETY: all external IRQs are disabled, the deadline vector is live.
    unsafe { core::arch::asm!("cpsie i", options(nostack)) }
}

pub fn feed() {
    write(SYSTICK + 8, 0);
    write(WATCHDOG, 0xaaaa);
}

/// Hash the running padded program in bounded slices. Never hold the
/// UART loop for a 55 KiB scan, or claim a CRC from the transport footer.
pub struct ImageCheck {
    crc: Option<slot_image::Crc>,
    offset: u32,
}

impl ImageCheck {
    pub fn new() -> Self {
        Self {
            crc: Some(slot_image::Crc::new()),
            offset: 0,
        }
    }

    pub fn advance(&mut self) -> Option<(u32, u32)> {
        let length = core::ptr::addr_of!(PROGRAM_BYTES) as u32;
        let crc = self.crc.as_mut()?;
        crc.update(&read(application_base() + self.offset).to_le_bytes());
        self.offset += 4;
        if self.offset == length {
            return Some((length, self.crc.take()?.finish()));
        }
        None
    }
}
