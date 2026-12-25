//! A debugger that halts the core must not look like a missed supervisor deadline.
//!
//! A probe halts the core for a moment when it attaches, reads or writes memory, or detaches.
//! TIM4 (the deadline), TIM2 (Embassy time) and the watchdog stand still meanwhile. TIM5 (fan
//! clock) and TIM8 (buzzer) keep running so that their outputs do not freeze at an arbitrary
//! level.
//!
//! `DBGMCU_APB1_FZ` acts only while a debugger halts the core. It keeps its value across a
//! system reset and clears at power-on, but some probes clear it when they attach. A deadline
//! missed while [`debugger_attached`] is therefore taken as a debug halt: the freeze is set
//! again and the deadline restarts (`sup_tick::recover_debug_halt`). Without a probe nothing
//! of this has an effect.

/// Stop TIM2, TIM4 and the watchdog while the core is halted by a debugger.
pub fn freeze_supervisor_timers_on_halt() {
    embassy_stm32::pac::DBGMCU.apb1fzr().modify(|w| {
        w.set_tim2(true);
        w.set_tim4(true);
        w.set_iwdg(true);
    });
}

/// Whether a debugger has enabled halting debug (`DHCSR.C_DEBUGEN`). Only a probe on SWD sets
/// it, and only a power-on reset clears it, so on a unit without a probe it is always false.
#[must_use]
pub fn debugger_attached() -> bool {
    cortex_m::peripheral::DCB::is_debugger_attached()
}
