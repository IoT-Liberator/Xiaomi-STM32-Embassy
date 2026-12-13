//! Timers that stop while a debugger halts the core.
//!
//! A probe halts the core for a moment when it attaches, reads or writes memory, or detaches.
//! The supervisor deadline on TIM4 kept counting through such a halt, so the next run of the
//! core took the missed-deadline fault stop; after the healthy mark that halts the firmware
//! (seen on the bench, 2026-12-04). Stopping TIM4, and TIM2 with it so that Embassy time does
//! not jump, makes a debug halt invisible to the supervisor. TIM5 (fan clock) and TIM8 (buzzer)
//! keep running so that their outputs do not freeze at an arbitrary level.
//!
//! `DBGMCU_APB1_FZ` acts only while the core is halted by a debugger; without one attached the
//! bits change nothing. The register keeps its value across a system reset and clears at power-on.
//!
//! Attaching probe-rs through the ST-Link V2 clears the register (bench, 2026-12-11: it read 0
//! after an attach although the firmware had set it), so the freeze alone does not hold. A
//! deadline missed while [`debugger_attached`] is taken as a debug halt instead: the freeze is
//! set again and the deadline restarts (`sup_tick::recover_debug_halt`). Without a probe the
//! supervisor is unchanged.

/// Stop TIM2 and TIM4 while the core is halted by a debugger.
pub fn freeze_supervisor_timers_on_halt() {
    // The simulation has no debugger halts to hide (and no DBGMCU model).
    #[cfg(not(feature = "sim"))]
    embassy_stm32::pac::DBGMCU.apb1fzr().modify(|w| {
        w.set_tim2(true);
        w.set_tim4(true);
    });
}

/// Whether a debugger has enabled halting debug (`DHCSR.C_DEBUGEN`). Only a probe on SWD sets
/// it, and only a power-on reset clears it, so on a unit without a probe it is always false.
#[must_use]
pub fn debugger_attached() -> bool {
    if cfg!(feature = "sim") {
        return false;
    }
    cortex_m::peripheral::DCB::is_debugger_attached()
}
