//! A loader that resets directly into the application gives us the stack
//! and vector table immediately. Mask before the first instruction, clear
//! inherited peripherals and count the attempt before initializing RAM.
//! After repeated failed starts, only an independent receiver can recover.
//! An application that must stage its own transfer stays stopped instead.
use super::retained_state;
use crate::drivers::watchdog;
use cortex_m::peripheral::{NVIC, SCB, SYST};
#[cfg(not(stm32f4))]
use embassy_stm32::pac::rcc::regs;
#[cfg(not(stm32f4))]
use embassy_stm32::pac::{self, RCC};
use purifier_core::boot::{Action, on_boot};

/// Iterations to wait for a clock, a few cycles each.
#[cfg(not(stm32f4))]
const CLOCK_WAIT: usize = 100_000;

// A loader must not deliver an interrupt before the first instruction.
// Mask immediately, without touching either stack. Then let cortex-m-rt
// select our stack and vector table before calling the preparation hook.
core::arch::global_asm!(
    ".section .text.__wrap_Reset,\"ax\",%progbits",
    ".global __wrap_Reset",
    ".type __wrap_Reset,%function",
    ".thumb_func",
    "__wrap_Reset:",
    "cpsid i",
    "b __real_Reset",
    ".size __wrap_Reset, . - __wrap_Reset",
    ".section .text.__pre_init,\"ax\",%progbits",
    ".global __pre_init",
    ".type __pre_init,%function",
    ".thumb_func",
    "__pre_init:",
    "b {prepare}",
    ".size __pre_init, . - __pre_init",
    prepare = sym prepare,
);

/// Touches registers and its stack.
extern "C" fn prepare() {
    // A hang from here on ends in a reset, and the start counts as failed. The
    // application feeds it at fixed points until its main loop runs.
    watchdog::start();
    // SAFETY: once per reset, in thread mode, interrupts masked, before any
    // driver exists.
    let ready = unsafe { clean_up() };
    let word = retained_state::begin_start();
    let (action, next) = on_boot(word);
    retained_state::write_record(next);
    if action == Action::ReturnToLoader {
        #[cfg(update_receiver = "page_mark")]
        super::loader::enter();
        #[cfg(update_receiver = "application")]
        retained_state::halt()
    }
    if !ready {
        // An unknown clock, and nothing is driven yet. The attempt stays counted.
        SCB::sys_reset()
    }
}

// The handoff requires a peripheral reset with one output continuously
// high. Preserve the entire port, set the latch first and return all its
// other pads to floating inputs. Backup registers retain the boot record.
#[cfg(reset_around_held_pad)]
const HANDOFF: (u8, u8) = processors::resources::gpio(
    crate::board::ACTIVE_TARGET
        .product()
        .board
        .schematic()
        .unwrap()
        .handoff_high
        .unwrap(),
);
#[cfg(reset_around_held_pad)]
const APB1_BLOCKS: u32 = 0x107e_c83f;
#[cfg(reset_around_held_pad)]
const APB2_BLOCKS: u32 = 0x0000_fffd & !(1 << (HANDOFF.0 + 2));

#[cfg(reset_around_held_pad)]
fn hold_across_reset() {
    const BANK: usize = HANDOFF.0 as usize;
    const PAD: usize = HANDOFF.1 as usize;
    const FLOATING: u32 = 0x4444_4444;
    const HIGH: u32 = FLOATING ^ (0x6 << (4 * (PAD % 8)));
    RCC.apb2enr().modify(|w| w.0 |= 1 << (BANK + 2));
    let bank = [pac::GPIOA, pac::GPIOB, pac::GPIOC, pac::GPIOD][BANK];
    bank.bsrr().write(|w| w.set_bs(PAD, true));
    bank.cr(PAD / 8).write_value(pac::gpio::regs::Cr(HIGH));
    bank.cr(1 - PAD / 8)
        .write_value(pac::gpio::regs::Cr(FLOATING));
}

/// Interrupt lines, 32 in each register.
const LINES: usize = crate::board::ACTIVE_TARGET
    .processor()
    .external_irqs
    .div_ceil(u32::BITS) as usize;

/// Disable SysTick and inherited interrupts. GD32 boards return to the
/// internal oscillator before changing the PLL. The handoff contract can require
/// resetting DMA and peripherals around a continuously asserted output.
/// The watchdog stays active. A failed clock switch aborts startup.
unsafe fn clean_up() -> bool {
    // SAFETY: the caller has the core and the peripherals to itself.
    let nvic = unsafe {
        (*SYST::PTR).csr.write(0);
        &*NVIC::PTR
    };
    // SAFETY: masked anyway.
    nvic.icer
        .iter()
        .take(LINES)
        .for_each(|r| unsafe { r.write(u32::MAX) });
    #[cfg(reset_around_held_pad)]
    hold_across_reset();
    // GD32 accepts a new multiplier only with the PLL off. Switch before
    // either HAL clock setup or a peripheral block reset.
    #[cfg(not(stm32f4))]
    if !on_internal_clock() {
        return false;
    }
    #[cfg(reset_around_held_pad)]
    reset_peripherals();
    // SAFETY: as above; pending PendSV and SysTick go too.
    unsafe {
        nvic.icpr.iter().take(LINES).for_each(|r| r.write(u32::MAX));
        (*SCB::PTR).icsr.write(1 << 27 | 1 << 25);
    }
    true
}

#[cfg(reset_around_held_pad)]
fn reset_peripherals() {
    RCC.ahbenr().modify(|w| {
        w.set_dma1en(true);
        w.set_dma2en(true);
    });
    for (dma, channels) in [(pac::DMA1, 7), (pac::DMA2, 5)] {
        for n in 0..channels {
            dma.ch(n).cr().write(|_| {});
        }
    }
    RCC.ahbenr().modify(|w| {
        w.set_dma1en(false);
        w.set_dma2en(false);
    });
    RCC.apb1rstr().write_value(regs::Apb1rstr(APB1_BLOCKS));
    RCC.apb2rstr().write_value(regs::Apb2rstr(APB2_BLOCKS));
    RCC.apb1rstr().write_value(regs::Apb1rstr(0));
    RCC.apb2rstr().write_value(regs::Apb2rstr(0));
    RCC.apb1enr().write_value(regs::Apb1enr(0));
    RCC.apb2enr().write_value(regs::Apb2enr(0));
}

#[cfg(not(stm32f4))]
fn on_internal_clock() -> bool {
    let wait = |done: fn() -> bool| (0..CLOCK_WAIT).any(|_| done());
    RCC.cr().modify(|w| w.set_hsion(true));
    if !wait(|| RCC.cr().read().hsirdy()) {
        return false;
    }
    RCC.cfgr().modify(|w| w.set_sw(pac::rcc::vals::Sw::HSI));
    if !wait(|| RCC.cfgr().read().sws() == pac::rcc::vals::Sw::HSI) {
        return false;
    }
    RCC.cr().modify(|w| {
        w.set_pllon(false);
        w.set_csson(false);
        w.set_hseon(false);
    });
    if !wait(|| !RCC.cr().read().pllrdy()) {
        return false;
    }
    // The multiplier takes a write only while the PLL is off.
    RCC.cfgr().write_value(regs::Cfgr(0));
    true
}
