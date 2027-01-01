//! Motor deadline interrupt and executor dispatch.
//! The timer programmed by `supervisor_timer.rs` raises the deadline IRQ above
//! BASEPRI. On a tick it pends the board’s dispatch interrupt, which signals the motor task. The task
//! executor runs on a spare SPI interrupt vector.
//! `fan/gated_timer.rs` owns the clock gated by the deadline timer, so the clock
//! can stop even if the task stalls. Timing policy is in
//! `mcu/crates/purifier-core/src/deadline.rs`.
//!
//! The polling cutoff uses SysTick in `mcu/apps/purifier/src/runtime/cooperative/boot.rs`.
//! A missed OLED deadline enters the shared fault path in boot/retained_state/.
//! With a debugger attached, `missed` rearms the timer through
//! `supervisor_timer::recover_debug_halt` to allow a breakpoint to resume.
use super::{critical, supervisor_timer};
use crate::board::wiring::{
    DEADLINE_IRQ, EXECUTOR_IRQ, MOTOR_TICK_IRQ, prioritize_motor_interrupts,
};
use cortex_m::peripheral::NVIC;
use embassy_executor::{InterruptExecutor, SendSpawner};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

static EXECUTOR: InterruptExecutor = InterruptExecutor::new();
pub(crate) static TICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Set priorities after all drivers have claimed their lines, before unmasking
/// interrupts. The returned spawner is reserved for the motor task.
pub fn start_motor_executor() -> SendSpawner {
    #[cfg(loader_entry = "reset")]
    super::debug_halt::freeze_supervisor_timers_on_halt();
    critical::lower_all_interrupts();
    prioritize_motor_interrupts();
    NVIC::unpend(DEADLINE_IRQ);
    NVIC::unpend(MOTOR_TICK_IRQ);
    // SAFETY: the deadline and motor dispatch vectors are bound before interrupts are enabled.
    unsafe {
        NVIC::unmask(DEADLINE_IRQ);
        NVIC::unmask(MOTOR_TICK_IRQ);
    }
    EXECUTOR.start(EXECUTOR_IRQ)
}

/// A late feed and the timer interrupt share one stop path.
fn stop() -> ! {
    crate::retained_state::fault(purifier_core::boot::why::DEADLINE, || {
        defmt::error!("fault: supervisor deadline missed")
    })
}

pub(crate) fn missed() {
    if super::debug_halt::debugger_attached() {
        supervisor_timer::recover_debug_halt();
    } else {
        stop();
    }
}

/// The deadline IRQ preempts critical sections. Signal only through the dispatch interrupt.
#[inline(always)]
pub(crate) fn on_deadline_interrupt() {
    match supervisor_timer::take_event() {
        supervisor_timer::TickEvent::Tick => NVIC::pend(MOTOR_TICK_IRQ),
        supervisor_timer::TickEvent::DeadlineMissed => missed(),
        supervisor_timer::TickEvent::None => {}
    }
}

pub(crate) fn dispatch_motor() {
    // SAFETY: only the board's dedicated executor vector calls this function.
    unsafe { EXECUTOR.on_interrupt() }
}
