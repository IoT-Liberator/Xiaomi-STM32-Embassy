//! Restore peripherals after the slot loader calls the application.
//! Direct-reset startup cleans up inherited state in reset_entry.rs.
//! For returning control to the slot loader during an update, see `update_entry.rs`.

// RM0402 §6.3.1–6.3.14, and Arm Cortex-M4 Devices Generic User Guide §4.3–4.4.
// External interrupt numbers 0 through 96 require ceil(97 / 32) words.
/// Number of implemented NVIC bitmap words.
pub const NVIC_WORD_COUNT: usize = NVIC_LINE_COUNT.div_ceil(u32::BITS as usize);
/// Number of external interrupt lines (0 through 96).
pub const NVIC_LINE_COUNT: usize = super::flash_map::EXTERNAL_IRQS as usize;
/// All bits of a reset or NVIC bitmap word.
pub const ALL_BITS: u32 = u32::MAX;
/// Reset pulse for each AHB and APB reset register.
pub const RESET_PULSE: u32 = ALL_BITS;
/// Reset value of RCC_PLLCFGR (RM0402 §6.3.2).
pub const PLLCFGR_RESET: u32 = 0x2400_3010;
/// Reset values of RCC_AHB1ENR, AHB2ENR and AHB3ENR (RM0402 §6.3.10–12).
pub const AHB_ENR_RESET: u32 = 0;
/// Reset value of RCC_APB1ENR (RM0402 §6.3.13).
pub const APB1_ENR_RESET: u32 = 0x0000_0400;
/// Reset value of RCC_APB2ENR (RM0402 §6.3.14).
pub const APB2_ENR_RESET: u32 = 0x0000_8000;
/// All implemented interrupt clear bits, with all interrupt enables zero (RM0402 §6.3.4).
pub const CIR_CLEAR: u32 = 0x00bf_0000;
/// RCC_CIR interrupt enable bits (RM0402 §6.3.4).
pub const CIR_ENABLE_MASK: u32 = 0x0000_3f00;
/// PendSV and SysTick clear-pending bits (Arm Cortex-M4 Devices Generic User Guide §4.3.3).
pub const SYSTEM_PENDING_CLEAR: u32 = (1 << 27) | (1 << 25);
/// HSI oscillator enable.
pub const HSION: u32 = 1 << 0;
/// HSI oscillator ready.
pub const HSIRDY: u32 = 1 << 1;
/// System clock switch field.
pub const SW_MASK: u32 = 3;
/// System clock switch status field.
pub const SWS_MASK: u32 = 3 << 2;
/// Oscillators disabled after switching to HSI.
pub const OSCILLATORS_OFF: u32 = (1 << 24) | (1 << 26) | (1 << 16) | (1 << 19);
/// External oscillator bypass.
pub const HSEBYP: u32 = 1 << 18;
/// HSE ready bit.
pub const HSERDY: u32 = 1 << 17;
/// Main PLL and PLLI2S ready bits.
pub const PLL_READY: u32 = (1 << 25) | (1 << 27);
/// Read-only oscillator status bits, excluded from RCC_CR writes.
pub const CLOCK_READY_BITS: u32 = HSIRDY | HSERDY | PLL_READY;
/// Maximum polling iterations per clock transition.
pub const CLOCK_WAIT_LIMIT: usize = 1024;

/// Disables everything the previous stage may have left running.
///
/// Restored to reset values: SysTick, the NVIC enable, pending and priority registers, the
/// system clock selection (HSI) with the oscillator and main PLL settings, the RCC interrupt
/// register, the flash access-control register, every peripheral (through the RCC reset
/// registers) and the peripheral clock enables. Not touched: the backup domain, `RCC_CSR`,
/// the watchdogs, `DBGMCU`, the low-power clock enables, `PLLI2SCFGR`, `SSCGR`, `DCKCFGR`
/// and the system control block apart from the two pending bits.
///
/// Returns with interrupts masked; the caller unmasks them once RAM is initialised.
/// Returns `false` when the core could not be put on HSI: the clock is then unknown and the
/// caller must not start the firmware (all peripherals have been reset all the same).
///
/// # Safety
/// Call exactly once, in thread mode, from `__pre_init`, before any driver exists. Touches no RAM statics.
#[cfg(feature = "hal")]
#[inline(always)]
#[must_use]
pub unsafe fn sanitize() -> bool {
    cortex_m::interrupt::disable();
    // SAFETY: the caller guarantees exclusive access before drivers exist.
    unsafe {
        stop_systick();
        disable_interrupts();
        let on_hsi = restore_clock();
        reset_peripherals();
        clear_pending();
        on_hsi
    }
}

/// Selects the run-time vector table (`.vector_table` of `cortex-m-rt`).
///
/// Until this call the start-up table at the head of the slot image is in use, whose entries do
/// not depend on RAM contents (`purifier/src/boot/slot_entry.rs`).
///
/// # Safety
/// Call once, with interrupts masked, after RAM is initialised and before any driver exists.
#[cfg(feature = "hal")]
pub unsafe fn select_runtime_vectors() {
    unsafe extern "C" {
        static __vector_table: u32;
    }
    let table = core::ptr::addr_of!(__vector_table) as u32;
    // SAFETY: the caller guarantees exclusive access; `__vector_table` is the linker symbol at
    // the start of the run-time table, which satisfies the VTOR alignment (checked at link time).
    unsafe { (*cortex_m::peripheral::SCB::PTR).vtor.write(table) };
}

#[cfg(feature = "hal")]
#[inline(always)]
unsafe fn stop_systick() {
    // SAFETY: called exclusively during pre-init; these are core registers.
    unsafe {
        let syst = &*cortex_m::peripheral::SYST::PTR;
        syst.csr.write(0);
        syst.rvr.write(0);
        syst.cvr.write(0);
        (*cortex_m::peripheral::SCB::PTR)
            .icsr
            .write(SYSTEM_PENDING_CLEAR);
    }
}

#[cfg(feature = "hal")]
#[inline(always)]
unsafe fn disable_interrupts() {
    // SAFETY: called exclusively during pre-init; four words cover all F412 lines.
    unsafe {
        let nvic = &*cortex_m::peripheral::NVIC::PTR;
        for register in nvic.icer.iter().take(NVIC_WORD_COUNT) {
            register.write(ALL_BITS);
        }
        clear_pending();
        let mut line = 0;
        while line < NVIC_LINE_COUNT {
            if let Some(priority) = nvic.ipr.get(line) {
                priority.write(0);
            }
            line += 1;
        }
    }
}

#[cfg(feature = "hal")]
#[inline(always)]
unsafe fn clear_pending() {
    // SAFETY: called exclusively during pre-init.
    unsafe {
        let nvic = &*cortex_m::peripheral::NVIC::PTR;
        for register in nvic.icpr.iter().take(NVIC_WORD_COUNT) {
            register.write(ALL_BITS);
        }
    }
}

#[cfg(feature = "hal")]
#[inline(always)]
unsafe fn restore_clock() -> bool {
    use embassy_stm32::pac::{self, rcc::regs};
    let rcc = pac::RCC;
    rcc.cr().modify(|r| r.0 |= HSION);
    let mut ready = false;
    for _ in 0..CLOCK_WAIT_LIMIT {
        if rcc.cr().read().0 & HSIRDY != 0 {
            ready = true;
            break;
        }
    }
    let mut switched = false;
    if ready {
        // Only the switch field first: the bus prescalers keep their values until the core
        // really runs from HSI, so no bus is over-clocked during the change (RM0402 §6.3.3).
        rcc.cfgr().modify(|r| r.0 &= !SW_MASK);
        for _ in 0..CLOCK_WAIT_LIMIT {
            if rcc.cfgr().read().0 & SWS_MASK == 0 {
                switched = true;
                break;
            }
        }
    }
    if switched {
        rcc.cfgr().write_value(regs::Cfgr(0));
        rcc.cr()
            .modify(|r| r.0 &= !(OSCILLATORS_OFF | CLOCK_READY_BITS));
        // HSEBYP can be changed only once HSE is stopped (RM0402 §6.3.1).
        for _ in 0..CLOCK_WAIT_LIMIT {
            if rcc.cr().read().0 & HSERDY == 0 {
                rcc.cr().modify(|r| r.0 &= !(HSEBYP | CLOCK_READY_BITS));
                break;
            }
        }
        // PLLCFGR's shared input divider requires both PLLs stopped (RM0402 §6.3.2).
        for _ in 0..CLOCK_WAIT_LIMIT {
            if rcc.cr().read().0 & PLL_READY == 0 {
                rcc.pllcfgr().write_value(regs::Pllcfgr(PLLCFGR_RESET));
                break;
            }
        }
        pac::FLASH.acr().write_value(pac::flash::regs::Acr(0));
    }
    rcc.cir().write_value(regs::Cir(CIR_CLEAR));
    switched
}

#[cfg(feature = "hal")]
#[inline(always)]
unsafe fn reset_peripherals() {
    use embassy_stm32::pac::{self, rcc::regs};
    let r = pac::RCC;
    r.ahb1rstr().write_value(regs::Ahb1rstr(RESET_PULSE));
    r.ahb2rstr().write_value(regs::Ahb2rstr(RESET_PULSE));
    r.ahb3rstr().write_value(regs::Ahb3rstr(RESET_PULSE));
    r.apb1rstr().write_value(regs::Apb1rstr(RESET_PULSE));
    r.apb2rstr().write_value(regs::Apb2rstr(RESET_PULSE));
    r.ahb1rstr().write_value(regs::Ahb1rstr(0));
    r.ahb2rstr().write_value(regs::Ahb2rstr(0));
    r.ahb3rstr().write_value(regs::Ahb3rstr(0));
    r.apb1rstr().write_value(regs::Apb1rstr(0));
    r.apb2rstr().write_value(regs::Apb2rstr(0));
    r.ahb1enr().write_value(regs::Ahb1enr(AHB_ENR_RESET));
    r.ahb2enr().write_value(regs::Ahb2enr(AHB_ENR_RESET));
    r.ahb3enr().write_value(regs::Ahb3enr(AHB_ENR_RESET));
    r.apb1enr().write_value(regs::Apb1enr(APB1_ENR_RESET));
    r.apb2enr().write_value(regs::Apb2enr(APB2_ENR_RESET));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_cover_handoff_resources() {
        for line in [15, 57, 58, 70, 96] {
            assert!(line / 32 < NVIC_WORD_COUNT);
            assert!(line < NVIC_LINE_COUNT);
        }
        assert_eq!(NVIC_LINE_COUNT.div_ceil(32), NVIC_WORD_COUNT);
        assert_eq!(RESET_PULSE & ((1 << 22) | 7), (1 << 22) | 7);
        assert_ne!(RESET_PULSE & (1 << 17), 0);
        assert_ne!(RESET_PULSE & (1 << 4), 0);
        assert_eq!(CIR_CLEAR & CIR_ENABLE_MASK, 0);
    }
}
