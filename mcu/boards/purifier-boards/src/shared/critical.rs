//! Critical sections that leave the supervisor deadline interrupt enabled.
//!
//! `critical_section::with` raises BASEPRI instead of setting PRIMASK. Every interrupt at
//! [`MASKED_FROM`] or less urgent is held off; the one interrupt configured above that level,
//! the supervisor deadline on TIM3 or TIM4, still preempts. A critical section, however long it lasts
//! (a log statement stalled in a blocking transport, for example), can therefore not keep the
//! deadline handler from stopping the fan clock.
//!
//! The price is one rule: code that runs at [`UNMASKED`] must not touch anything a critical
//! section protects. The deadline handler obeys it by construction: it reads and writes timer and
//! GPIO registers, pends an interrupt, and never returns from a missed deadline.
//!
//! What still masks the deadline interrupt: PRIMASK (the start-up code before `main` unmasks,
//! and the fault handlers, which never return) and a processor that executes nothing at all.
//! For those the hardware gate remains (SUPERVISOR_DEADLINE.md).
use embassy_stm32::interrupt::Priority;

/// Most urgent priority that a critical section still masks.
pub const MASKED_FROM: Priority = Priority::P1;
/// Priority above every critical section, reserved for the supervisor deadline interrupt.
pub const UNMASKED: Priority = Priority::P0;
/// Priority every interrupt line gets before the board's own assignments.
pub const DEFAULT: Priority = Priority::P2;

struct RaisedBasepri;
critical_section::set_impl!(RaisedBasepri);

// SAFETY: single core. Raising BASEPRI to `MASKED_FROM` excludes every interrupt that may
// use critical sections: `lower_all_interrupts` puts all lines at or below that level before
// interrupts are first unmasked, and only the deadline handler is raised above it. Sections nest
// through the saved previous value, and a section entered with PRIMASK set stays masked.
unsafe impl critical_section::Impl for RaisedBasepri {
    unsafe fn acquire() -> critical_section::RawRestoreState {
        let previous = cortex_m::register::basepri::read();
        // BASEPRI_MAX only ever raises the mask, so a nested section cannot lower the level
        // of the section around it.
        cortex_m::register::basepri_max::write(MASKED_FROM as u8);
        previous
    }

    unsafe fn release(previous: critical_section::RawRestoreState) {
        // SAFETY: `previous` is the value `acquire` returned for this section.
        unsafe { cortex_m::register::basepri::write(previous) };
    }
}

/// Whether the code that was interrupted held a critical section.
///
/// For the handler that runs above the mask: BASEPRI is not changed by exception entry, so
/// it still shows the state of the interrupted code.
#[must_use]
pub fn interrupted_a_critical_section() -> bool {
    cortex_m::register::basepri::read() != 0
}

/// Finish startup with every implemented priority bit used for preemption.
/// Clear both masks in one instruction, including any inherited FAULTMASK.
///
/// # Safety
/// Call only after all drivers and priorities are installed, outside any
/// critical section and with interrupts still masked by PRIMASK.
pub unsafe fn unmask() {
    // SAFETY: privileged startup, no remaining user of the loader's mask.
    unsafe {
        // VECTKEY, PRIGROUP = 0, no system reset request.
        (*cortex_m::peripheral::SCB::PTR).aircr.write(0x05fa_0000);
        cortex_m::register::basepri::write(0);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        core::arch::asm!("cpsie if", options(nostack, preserves_flags));
    }
}

/// Puts every interrupt line at [`DEFAULT`], below the critical-section mask.
///
/// The HAL enables several lines during start-up and leaves them, like every line after
/// reset, at the most urgent level, where a critical section would no longer exclude their
/// handlers. Call after the HAL and all drivers are initialised and before interrupts are
/// unmasked; give individual lines their final levels afterwards.
pub fn lower_all_interrupts() {
    // SAFETY: only the NVIC priority registers are written, before interrupts are unmasked.
    let nvic = unsafe { &*cortex_m::peripheral::NVIC::PTR };
    const LINES: usize = if cfg!(any(feature = "mb3", feature = "meb1")) {
        97
    } else {
        60
    };
    for priority in nvic.ipr.iter().take(LINES) {
        // SAFETY: any value is a valid priority; unimplemented low bits read as zero.
        unsafe { priority.write(DEFAULT as u8) };
    }
}
