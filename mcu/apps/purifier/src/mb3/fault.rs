//! Fault handlers stop the fan before diagnostics, then reset. The next start decides
//! whether it runs (BOOT_ATTEMPT.md). Reset also restores TIM5 and GPIO ports to reset state. A blocked logger prevents the reset,
//! just as it prevents repeated stops; the clock has already been stopped once.
use core::sync::atomic::{AtomicBool, Ordering};
use cortex_m_rt::exception;
use purifier_boards::boot_attempt::why;

static LOGGING: AtomicBool = AtomicBool::new(false);

#[inline(always)]
fn stop() {
    purifier_boards::fan_clock::emergency_stop();
    purifier_boards::buzzer::emergency_silence();
}

fn stop_then_reset_or_halt(why: u8) -> ! {
    cortex_m::interrupt::disable();
    stop();
    purifier_boards::boot_attempt::note_stop(why);
    let word = purifier_boards::boot_attempt::read();
    if purifier_boards::boot_attempt::after_fault(word)
        == purifier_boards::boot_attempt::AfterFault::Reset
    {
        cortex_m::peripheral::SCB::sys_reset();
    }
    stay_stopped()
}

/// Nothing runs until a power cycle.
fn stay_stopped() -> ! {
    loop {
        stop();
        // Once started it cannot be stopped, and its reset would end the halt.
        purifier_boards::watchdog::feed();
        // Re-assert the stop roughly every millisecond; the exact period does not matter,
        // nothing else can run any more.
        cortex_m::asm::delay(purifier_boards::clocks::SYSCLK_HZ / 1000);
    }
}

/// Stop and apply the fault policy when the host never answered (`healthy::HOST_ANSWER_BOUND`).
/// It runs before the healthy mark, so the policy resets.
pub fn host_never_answered() -> ! {
    stop_then_reset_or_halt(why::NO_HOST)
}

/// Stop and apply the fault policy after the supervisor deadline expires.
pub fn supervisor_deadline_missed() -> ! {
    // The deadline interrupt preempts critical sections. The logger holds one for a whole
    // statement, so if the interrupted code was inside any, the logger may be in the middle
    // of a frame and must not be entered again. Sampled first: nothing below changes it.
    let logger_may_be_busy = purifier_boards::critical::interrupted_a_critical_section();
    cortex_m::interrupt::disable();
    stop();
    if !logger_may_be_busy && !LOGGING.swap(true, Ordering::Relaxed) {
        defmt::error!("fault: supervisor deadline missed");
        defmt::flush();
    }
    stop_then_reset_or_halt(why::DEADLINE)
}

#[defmt::panic_handler]
fn defmt_panic() -> ! {
    stop_then_reset_or_halt(why::PANIC)
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    cortex_m::interrupt::disable();
    stop();
    if !LOGGING.swap(true, Ordering::Relaxed) {
        // Not what and where: that would put the messages and source paths of every crate into
        // the file.
        defmt::error!("fault: panic");
        defmt::flush();
    }
    stop_then_reset_or_halt(why::PANIC)
}

pub fn hard_fault_halt() -> ! {
    cortex_m::interrupt::disable();
    stop();
    if !LOGGING.swap(true, Ordering::Relaxed) {
        defmt::error!("fault: HardFault");
        defmt::flush();
    }
    stop_then_reset_or_halt(why::FAULT)
}

// SAFETY: the runtime invokes this exception handler with the active exception number.
#[exception]
unsafe fn DefaultHandler(irqn: i16) -> ! {
    cortex_m::interrupt::disable();
    stop();
    if !LOGGING.swap(true, Ordering::Relaxed) {
        defmt::error!("fault: unexpected interrupt {}", irqn);
        defmt::flush();
    }
    stop_then_reset_or_halt(why::FAULT)
}
