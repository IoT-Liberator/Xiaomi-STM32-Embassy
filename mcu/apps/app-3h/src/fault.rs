//! Fault handlers stop the fan before diagnostics, then reset. The next start decides
//! whether it runs (BOOT_ATTEMPT.md). Reset also restores TIM5 and GPIO ports to reset state. A blocked logger prevents the reset,
//! just as it prevents repeated stops; the clock has already been stopped once.
use board_3h::boot_attempt::why;
use core::sync::atomic::{AtomicBool, Ordering};
use cortex_m_rt::exception;

static LOGGING: AtomicBool = AtomicBool::new(false);

#[inline(always)]
fn stop() {
    board_3h::fan_clock::emergency_stop();
    board_3h::buzzer::emergency_silence();
}

fn stop_then_reset_or_halt(why: u8) -> ! {
    cortex_m::interrupt::disable();
    stop();
    board_3h::boot_attempt::note_stop(why);
    let word = board_3h::boot_attempt::read();
    if board_3h::boot_attempt::after_fault(word) == board_3h::boot_attempt::AfterFault::Reset {
        cortex_m::peripheral::SCB::sys_reset();
    }
    stay_stopped()
}

/// Nothing runs until a power cycle.
fn stay_stopped() -> ! {
    loop {
        stop();
        // Once started it cannot be stopped, and its reset would end the halt.
        board_3h::watchdog::feed();
        // Re-assert the stop roughly every millisecond; the exact period does not matter,
        // nothing else can run any more.
        cortex_m::asm::delay(board_3h::clocks::SYSCLK_HZ / 1000);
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
    let logger_may_be_busy = board_3h::critical::interrupted_a_critical_section();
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

// The vector points directly here: no compiler-generated prologue can touch
// the potentially exhausted MSP before it is restored to the top of RAM.
core::arch::global_asm!(
    ".section .HardFault.user,\"ax\",%progbits",
    ".global HardFault",
    ".type HardFault,%function",
    ".thumb_func",
    "HardFault:",
    "ldr r0, =_stack_start",
    "msr msp, r0",
    "ldr r0, ={halt}",
    "bx r0",
    ".ltorg",
    halt = sym hard_fault_halt,
);

#[unsafe(export_name = "__fault_hard_fault_halt")]
extern "C" fn hard_fault_halt() -> ! {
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
