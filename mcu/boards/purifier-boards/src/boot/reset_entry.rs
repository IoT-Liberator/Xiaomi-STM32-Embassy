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

/// Every block of this part that a firmware of this board uses, in the
/// peripheral reset registers.
/// Not the backup registers' block: they keep the notes of the last run.
#[cfg(feature = "wiring-ac-m15-sc-b01")]
const APB1_BLOCKS: u32 = 0x107e_c83f;
/// Not GPIOC: PC8 stays high from the loader on.
#[cfg(feature = "wiring-ac-m15-sc-b01")]
const APB2_BLOCKS: u32 = 0x0000_ffed;

/// PC8 most likely feeds the Wi-Fi module: low even for a moment, it starts
/// again. Drive it before anything else, and put the other pins of the port
/// back to inputs, as their reset does.
#[cfg(feature = "wiring-ac-m15-sc-b01")]
fn hold_wifi() {
    RCC.apb2enr().modify(|w| w.set_gpiocen(true));
    pac::GPIOC.bsrr().write(|w| w.set_bs(8, true));
    pac::GPIOC
        .cr(1)
        .write_value(pac::gpio::regs::Cr(0x4444_4442));
    pac::GPIOC
        .cr(0)
        .write_value(pac::gpio::regs::Cr(0x4444_4444));
}

/// Interrupt lines, 32 in each register.
const LINES: usize = crate::board::ACTIVE_TARGET
    .processor()
    .external_irqs
    .div_ceil(u32::BITS) as usize;

/// Disable SysTick and inherited interrupts. GD32 boards return to the
/// internal oscillator before changing the PLL. Only the 4 Pro also resets
/// DMA and peripheral blocks while keeping the Wi-Fi supply asserted.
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
    #[cfg(feature = "wiring-ac-m15-sc-b01")]
    hold_wifi();
    // GD32 accepts a new multiplier only with the PLL off. Switch before
    // either the HAL clock setup or the 4 Pro's power block reset.
    #[cfg(not(stm32f4))]
    if !on_internal_clock() {
        return false;
    }
    #[cfg(feature = "wiring-ac-m15-sc-b01")]
    reset_peripherals();
    // SAFETY: as above; pending PendSV and SysTick go too.
    unsafe {
        nvic.icpr.iter().take(LINES).for_each(|r| r.write(u32::MAX));
        (*SCB::PTR).icsr.write(1 << 27 | 1 << 25);
    }
    true
}

#[cfg(feature = "wiring-ac-m15-sc-b01")]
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
