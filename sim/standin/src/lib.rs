//! What the two stand-in images share: registers, the UART, the flash controller, a millisecond
//! tick. Our own code, written from the reference manual of the part and from
//! `docs/firmware/bootloaders.md`. Nothing here comes from a manufacturer image.
//!
//! STAND-IN, simulation only. It has never run on a device and must never be flashed.
#![no_std]
// A branch to itself is what a simulator recognises as "stopped here"; nothing sleeps on purpose.
#![allow(clippy::empty_loop)]

use core::ptr::{read_volatile, write_volatile};
use core::sync::atomic::{AtomicU32, Ordering};

pub const FLAG: u32 = 0x0800_8000;
pub const PRIMARY: u32 = 0x0800_C000;
pub const STAGING: u32 = 0x0804_0000;
pub const STAGING_BYTES: u32 = 0x4_0000;
pub const FLASH_END: u32 = 0x0808_0000;
pub const APP_VECTORS: u32 = PRIMARY + 0x200;

pub const USART1: u32 = 0x4001_1000;
pub const USART2: u32 = 0x4000_4400;
const RCC: u32 = 0x4002_3800;
const GPIOA: u32 = 0x4002_0000;
const FLASH: u32 = 0x4002_3C00;
const SYST_CSR: u32 = 0xE000_E010;
const SYST_RVR: u32 = 0xE000_E014;
const SYST_CVR: u32 = 0xE000_E018;
pub const VTOR: u32 = 0xE000_ED08;
const AIRCR: u32 = 0xE000_ED0C;
pub const NVIC_ISER: u32 = 0xE000_E100;
pub const NVIC_ICER: u32 = 0xE000_E180;

/// Entries of the vector table: 16 system exceptions and the 97 interrupt lines of the part.
pub const VECTORS: usize = 16 + 97;

#[inline(always)]
pub fn rd(address: u32) -> u32 {
    // SAFETY: every caller passes a register or flash address of the STM32F412.
    unsafe { read_volatile(address as *const u32) }
}

#[inline(always)]
pub fn wr(address: u32, value: u32) {
    // SAFETY: as for `rd`.
    unsafe { write_volatile(address as *mut u32, value) }
}

#[inline(always)]
pub fn flash_byte(address: u32) -> u8 {
    // SAFETY: callers stay inside the flash of the part.
    unsafe { read_volatile(address as *const u8) }
}

/// One entry of a vector table: an address, or a handler.
#[derive(Clone, Copy)]
#[repr(C)]
pub union Vector {
    pub handler: unsafe extern "C" fn(),
    pub reset: unsafe extern "C" fn() -> !,
    pub word: usize,
}
// SAFETY: the table is immutable.
unsafe impl Sync for Vector {}

static TICKS: AtomicU32 = AtomicU32::new(0);

/// The SysTick handler of both images.
///
/// # Safety
/// Called by the processor only, through the vector table.
pub unsafe extern "C" fn tick() {
    TICKS.store(
        TICKS.load(Ordering::Relaxed).wrapping_add(1),
        Ordering::Relaxed,
    );
}

/// Anything else: stop where a debugger or the simulator can see it.
///
/// # Safety
/// Called by the processor only, through the vector table.
pub unsafe extern "C" fn unexpected() {
    loop {}
}

/// Sleeps until the next interrupt, which is the tick: a simulator can skip the time instead of
/// executing a wait loop. With the tick interrupt off it does not come back.
#[inline(always)]
pub fn idle() {
    // SAFETY: `wfi` has no effect on memory or registers.
    unsafe { core::arch::asm!("wfi", options(nomem, nostack, preserves_flags)) }
}

pub fn now() -> u32 {
    TICKS.load(Ordering::Relaxed)
}

/// Waits on the tick, so it never ends while the tick interrupt is off (section 5.1 relies on it).
pub fn delay(ms: u32) {
    let start = now();
    while now().wrapping_sub(start) < ms {
        idle();
    }
}

/// A 1 ms tick from a 16 MHz core clock: the reload value the hand-off leaves (section 4.3 as
/// the simulation scenarios preset it).
pub fn tick_start() {
    TICKS.store(0, Ordering::Relaxed);
    wr(SYST_RVR, 15_999);
    wr(SYST_CVR, 0);
    wr(SYST_CSR, 7);
}

/// SysTick keeps counting, its interrupt is off: `CTRL = 0x5` (section 4.3).
pub fn tick_interrupt_off() {
    wr(SYST_CSR, 5);
}

/// Clocks of the peripherals used, PA9/PA10 as USART1 and PA2 as the USART2 transmitter, both
/// UARTs enabled with the divisors of section 4.3.
pub fn uarts_start() {
    wr(RCC + 0x30, rd(RCC + 0x30) | 0x7 | 1 << 22); // GPIOA, GPIOB, GPIOC, DMA2
    wr(RCC + 0x40, rd(RCC + 0x40) | 1 << 17); // USART2
    wr(RCC + 0x44, rd(RCC + 0x44) | 1 << 4); // USART1
    let moder = rd(GPIOA) & !(3 << 4 | 3 << 18 | 3 << 20);
    wr(GPIOA, moder | 2 << 4 | 2 << 18 | 2 << 20);
    wr(GPIOA + 0x20, rd(GPIOA + 0x20) & !(0xF << 8) | 7 << 8);
    wr(GPIOA + 0x24, rd(GPIOA + 0x24) & !(0xFF << 4) | 0x77 << 4);
    for (uart, divisor) in [(USART1, 0x1E6), (USART2, 0xF3)] {
        wr(uart + 0x08, divisor);
        wr(uart + 0x0C, 0x200C); // UE, TE, RE
    }
}

pub fn send(bytes: &[u8]) {
    for &byte in bytes {
        while rd(USART1) & 0x80 == 0 {}
        wr(USART1 + 4, byte as u32);
    }
}

/// Wait for the final stop bit before resetting the USART with the MCU.
pub fn finish_transmission() {
    const TC: u32 = 1 << 6;
    while rd(USART1) & TC == 0 {}
}

pub fn receive() -> Option<u8> {
    if rd(USART1) & 0x20 != 0 {
        Some(rd(USART1 + 4) as u8)
    } else {
        None
    }
}

/// One byte, or `None` after `ms` without one.
pub fn receive_within(ms: u32) -> Option<u8> {
    let start = now();
    loop {
        if let Some(byte) = receive() {
            return Some(byte);
        }
        if now().wrapping_sub(start) >= ms {
            return None;
        }
        idle();
    }
}

const KEYR: u32 = FLASH + 0x04;
const SR: u32 = FLASH + 0x0C;
const CR: u32 = FLASH + 0x10;
const BSY: u32 = 1 << 16;
const LOCK: u32 = 1 << 31;

fn flash_open() {
    wr(KEYR, 0x4567_0123);
    wr(KEYR, 0xCDEF_89AB);
}

fn flash_close() {
    while rd(SR) & BSY != 0 {}
    wr(CR, 0);
    wr(CR, LOCK);
}

/// Erases one sector, byte program size.
pub fn erase(sector: u32) {
    flash_open();
    wr(CR, 2 | sector << 3);
    wr(CR, 2 | sector << 3 | 1 << 16);
    flash_close();
}

/// Programs bytes one at a time, as the stock bootloader does (sections 6 and 7 count one flash
/// operation per byte).
pub fn program(address: u32, bytes: &[u8]) {
    flash_open();
    wr(CR, 1);
    for (offset, &byte) in bytes.iter().enumerate() {
        // SAFETY: callers pass addresses inside the flag sector or the two slots.
        unsafe { write_volatile((address + offset as u32) as *mut u8, byte) };
        while rd(SR) & BSY != 0 {}
    }
    flash_close();
}

/// Programs `length` bytes at `to` with the flash contents at `from`, one byte at a time and in
/// ascending order, reading each byte just before it is written (an image longer than the
/// primary slot is copied over its own source, section 4.2).
pub fn copy(to: u32, from: u32, length: u32) {
    flash_open();
    wr(CR, 1);
    let mut offset = 0;
    while offset < length {
        // SAFETY: callers pass ranges inside the two slots.
        unsafe { write_volatile((to + offset) as *mut u8, flash_byte(from + offset)) };
        while rd(SR) & BSY != 0 {}
        offset += 1;
    }
    flash_close();
}

pub fn system_reset() -> ! {
    wr(AIRCR, 0x05FA_0004);
    loop {}
}

/// True when the second space-separated word of `line` starts with `update_fw` (section 5).
pub fn is_offer(line: &[u8]) -> bool {
    let Some(space) = line.iter().position(|&byte| byte == b' ') else {
        return false;
    };
    let mut rest = &line[space..];
    while let [b' ', tail @ ..] = rest {
        rest = tail;
    }
    rest.starts_with(b"update_fw")
}
