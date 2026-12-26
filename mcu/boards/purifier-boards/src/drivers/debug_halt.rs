//! Keep the deadline and the system tick in step with the core during a debug halt.
//! A probe can clear the freeze bits. `supervisor_timer::recover_debug_halt` puts them back.

/// Freeze the time driver, supervisor timer and watchdog on a debug halt.
pub fn freeze_supervisor_timers_on_halt() {
    #[cfg(any(feature = "mb3", feature = "meb1"))]
    let freeze = embassy_stm32::pac::DBGMCU.apb1fzr();
    #[cfg(not(any(feature = "mb3", feature = "meb1")))]
    let freeze = embassy_stm32::pac::DBGMCU.cr();
    freeze.modify(|w| {
        #[cfg(feature = "mb3")]
        w.set_tim2(true);
        #[cfg(not(feature = "mb3"))]
        w.set_tim5(true);
        #[cfg(feature = "vb4")]
        w.set_tim3(true);
        #[cfg(not(feature = "vb4"))]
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
