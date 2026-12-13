//! Fault handlers stop the fan before diagnostics. The 2026-11-13 owner decision
//! resets before the healthy mark and halts afterwards (BOOT_ATTEMPT.md). Reset also
//! restores TIM5 and GPIO ports to reset state. A blocked logger prevents the reset,
//! just as it prevents repeated stops; the clock has already been stopped once.
use core::sync::atomic::{AtomicBool, Ordering};
use cortex_m_rt::exception;

static LOGGING: AtomicBool = AtomicBool::new(false);

#[inline(always)]
fn stop() {
    #[cfg(not(feature = "mutant-fault-keeps-fan"))]
    board_3h::fan_clock::emergency_stop();
    #[cfg(not(feature = "mutant-fault-keeps-buzzer"))]
    board_3h::buzzer::emergency_silence();
}

fn stop_then_reset_or_halt() -> ! {
    cortex_m::interrupt::disable();
    stop();
    let word = board_3h::boot_attempt::read();
    let decision = board_3h::boot_attempt::after_fault(word);
    let reset = if cfg!(feature = "mutant-fault-always-halts") {
        false
    } else if cfg!(feature = "mutant-fault-always-resets") {
        true
    } else {
        decision == board_3h::boot_attempt::AfterFault::Reset
    };
    if reset {
        cortex_m::peripheral::SCB::sys_reset();
    }
    loop {
        stop();
        // Re-assert the stop roughly every millisecond; the exact period does not matter,
        // nothing else can run any more.
        cortex_m::asm::delay(board_3h::clocks::SYSCLK_HZ / 1000);
    }
}

/// Stop and apply the fault policy when the host never answered (`healthy::HOST_ANSWER_BOUND`).
/// It runs before the healthy mark, so the policy resets.
pub fn host_never_answered() -> ! {
    stop_then_reset_or_halt()
}

/// Stop and apply the fault policy after the supervisor deadline expires.
#[cfg_attr(feature = "mutant-deadline-irq-ignored", allow(dead_code))]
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
    stop_then_reset_or_halt()
}

#[defmt::panic_handler]
fn defmt_panic() -> ! {
    stop_then_reset_or_halt()
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo<'_>) -> ! {
    cortex_m::interrupt::disable();
    stop();
    if !LOGGING.swap(true, Ordering::Relaxed) {
        defmt::error!("fault: panic {}", defmt::Display2Format(info));
        defmt::flush();
    }
    stop_then_reset_or_halt()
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
    stop_then_reset_or_halt()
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
    stop_then_reset_or_halt()
}

#[cfg(feature = "sim-fault-inject")]
#[used]
#[unsafe(no_mangle)]
pub static SIM_FAULT_REQUEST: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
#[cfg(feature = "sim-fault-inject")]
pub static SUPERVISOR_PANIC: AtomicBool = AtomicBool::new(false);
#[cfg(feature = "sim-fault-inject")]
pub static SUPERVISOR_STALL: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "sim-fault-inject")]
#[embassy_executor::task]
pub async fn fault_inject_task() {
    loop {
        embassy_time::Timer::after_millis(10).await;
        match SIM_FAULT_REQUEST.swap(0, Ordering::Relaxed) {
            1 => panic!("injected"),
            2 => cortex_m::asm::udf(),
            3 => {
                cortex_m::peripheral::NVIC::pend(embassy_stm32::interrupt::SPI5);
                // SAFETY: SPI5 is deliberately unbound in this simulation-only build.
                unsafe { cortex_m::peripheral::NVIC::unmask(embassy_stm32::interrupt::SPI5) };
            }
            5 => SUPERVISOR_PANIC.store(true, Ordering::Relaxed),
            6 => SUPERVISOR_STALL.store(true, Ordering::Relaxed),
            7 => {
                cortex_m::interrupt::disable();
                loop {
                    core::hint::spin_loop();
                }
            }
            // A critical section that never ends, e.g. a log statement stalled in a blocking
            // transport: every interrupt below the mask is held off, the supervisor included.
            8 => critical_section::with(|_| {
                loop {
                    core::hint::spin_loop();
                }
            }),
            _ => {}
        }
    }
}
