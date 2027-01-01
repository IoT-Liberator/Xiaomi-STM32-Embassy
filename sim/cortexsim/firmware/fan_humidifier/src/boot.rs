//! CortexSim reset entry. The host supplies both vector tables and a minimal
//! handoff. The M0 application owns SRAM remapping and watchdog service.

use crate::registers::{MAILBOX, RCC, read, update, write};
use core::arch::asm;
use stm32f0_wiring::independent_watchdog;

// The simulation host installs the application vectors in the 256 bytes
// preceding the probe text. No physical loader is assumed.
const APPLICATION_VECTORS: u32 = 0x0800_2000;

const SRAM: u32 = 0x2000_0000;
const SYSCFG: u32 = 0x4001_0000;
const IWDG: u32 = 0x4000_3000;
const RESET_CAUSE: u32 = RCC + 0x24;
const POWER_ON: u32 = 1 << 27;

// The first 48 SRAM words are vectors. These diagnostic words survive a
// system reset. They never hold an application request or affect power.
const SIGNATURE: u32 = SRAM + 0xc0;
const STARTS: u32 = SRAM + 0xc4;
const CAUSE: u32 = SRAM + 0xc8;
const EXCEPTION: u32 = SRAM + 0xcc;
const PREVIOUS_EXCEPTION: u32 = SRAM + 0xd0;
const PREVIOUS_STATUS: u32 = SRAM + 0xd4;
const MAGIC: u32 = 0x4630_534d;

#[unsafe(no_mangle)]
pub extern "C" fn reset() -> ! {
    // IRQ delivery is masked by the synthetic loader. ARMv6-M fetches
    // exceptions from address zero, with no VTOR on this part.
    for index in 0..48 {
        write(SRAM + index * 4, read(APPLICATION_VECTORS + index * 4));
    }
    update(RCC + 0x18, 0, 1); // SYSCFG clock
    update(SYSCFG, 3, 3); // map SRAM at zero
    // SAFETY: finish the remap and synchronize instruction fetch before
    // enabling interrupts. The model enters in privileged Thread mode.
    unsafe { asm!("dsb", "isb", "cpsie i", options(nostack)) };

    record_reset();
    // A simulator choice: 1,280 ticks at 40 kHz / 4 give 128 ms. This
    // accommodates the longest complete radio frame at 115,200 baud.
    write(IWDG, 0xcccc);
    write(IWDG, 0x5555);
    let timing = independent_watchdog(128);
    write(IWDG + 4, timing.pr);
    write(IWDG + 8, timing.rlr);
    while read(IWDG + 0x0c) & 3 != 0 {}
    feed();
    crate::probe()
}

fn record_reset() {
    let flags = read(RESET_CAUSE);
    let warm = flags & POWER_ON == 0 && read(SIGNATURE) == MAGIC;
    let previous = |at| if warm { read(at) } else { 0 };
    write(STARTS, previous(STARTS).wrapping_add(1));
    write(CAUSE, flags);
    write(PREVIOUS_EXCEPTION, previous(EXCEPTION));
    write(PREVIOUS_STATUS, previous(MAILBOX + 8));
    write(EXCEPTION, 0);
    write(SIGNATURE, MAGIC);
    update(RESET_CAUSE, 0, 1 << 24); // clear sticky reset flags
    // The host retains its selector. Abandon both the old time base
    // and any partial observation before the next handshake.
    write(MAILBOX + 4, 0);
    write(MAILBOX + 8, 0);
    write(MAILBOX + 12, 0);
}

pub fn feed() {
    write(IWDG, 0xaaaa);
}

#[unsafe(no_mangle)]
pub extern "C" fn exception() -> ! {
    let ipsr: u32;
    // SAFETY: read the active exception number without modifying CPU state.
    unsafe { asm!("mrs {}, ipsr", out(reg) ipsr, options(nomem, nostack, preserves_flags)) };
    write(EXCEPTION, ipsr);
    loop {
        // SAFETY: no exception should return into the simulation probe.
        // Leave the watchdog running so the peer can observe its reset.
        unsafe { asm!("wfi", options(nomem, nostack)) };
    }
}
