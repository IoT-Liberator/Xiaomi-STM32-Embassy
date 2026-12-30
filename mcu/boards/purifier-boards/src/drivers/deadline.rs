//! Motor deadline interrupt and executor dispatch.
//! The timer programmed by `supervisor_timer.rs` raises the deadline IRQ above
//! BASEPRI. On a tick it pends SDIO, which signals the motor task. The task
//! executor runs on a spare SPI interrupt vector.
//! `fan/gated_timer.rs` owns the clock gated by the deadline timer, so the clock
//! can stop even if the task stalls. Timing policy is in
//! `mcu/crates/purifier-core/src/deadline.rs`.
//!
//! The polling cutoff uses SysTick in `mcu/apps/purifier/src/runtime/segments/boot.rs`.
//! A missed OLED deadline enters the shared fault path in boot/retained_state/.
//! With a debugger attached, `missed` rearms the timer through
//! `supervisor_timer::recover_debug_halt` to allow a breakpoint to resume.
use super::{critical, supervisor_timer};
use cortex_m::peripheral::NVIC;
use embassy_executor::{InterruptExecutor, SendSpawner};
use embassy_stm32::interrupt;
use embassy_stm32::interrupt::{Priority, typelevel::Interrupt as _};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

#[cfg(feature = "vb4")]
use interrupt::TIM3 as DEADLINE;
#[cfg(not(feature = "vb4"))]
use interrupt::TIM4 as DEADLINE;

static EXECUTOR: InterruptExecutor = InterruptExecutor::new();
pub(crate) static TICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Set priorities after all drivers have claimed their lines, before unmasking
/// interrupts. The returned spawner is reserved for the motor task.
pub fn start_motor_executor() -> SendSpawner {
    use interrupt::typelevel as irq;
    #[cfg(not(feature = "mb3"))]
    super::debug_halt::freeze_supervisor_timers_on_halt();
    critical::lower_all_interrupts();
    #[cfg(feature = "vb4")]
    irq::TIM3::set_priority(critical::UNMASKED);
    #[cfg(not(feature = "vb4"))]
    irq::TIM4::set_priority(critical::UNMASKED);
    irq::SDIO::set_priority(Priority::P5);
    irq::USART1::set_priority(Priority::P7);
    #[cfg(feature = "mb3")]
    {
        irq::USART6::set_priority(Priority::P7);
        irq::EXTI9_5::set_priority(Priority::P7);
    }
    #[cfg(not(feature = "mb3"))]
    irq::USART2::set_priority(Priority::P7);
    #[cfg(not(any(feature = "meb1", feature = "mb3")))]
    irq::UART4::set_priority(Priority::P7);
    #[cfg(any(feature = "meb1", feature = "mb3"))]
    irq::SPI4::set_priority(Priority::P6);
    #[cfg(not(any(feature = "meb1", feature = "mb3")))]
    irq::SPI3::set_priority(Priority::P6);
    NVIC::unpend(DEADLINE);
    NVIC::unpend(interrupt::SDIO);
    // SAFETY: the deadline vector and SDIO are bound before interrupts are enabled.
    unsafe {
        NVIC::unmask(DEADLINE);
        NVIC::unmask(interrupt::SDIO);
    }
    #[cfg(any(feature = "meb1", feature = "mb3"))]
    let line = interrupt::SPI4;
    #[cfg(not(any(feature = "meb1", feature = "mb3")))]
    let line = interrupt::SPI3;
    EXECUTOR.start(line)
}

/// A late feed and the timer interrupt share one stop path. The deadline
/// can preempt the RTT logger, which holds a critical section for a whole
/// frame. In that case do not reenter it.
fn stop() -> ! {
    use crate::retained_state::{fault, fault_with_diagnostics};
    use purifier_core::boot::why;
    if critical::interrupted_a_critical_section() {
        fault(why::DEADLINE);
    }
    fault_with_diagnostics(why::DEADLINE, || {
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

/// The deadline IRQ preempts critical sections. Signal only through SDIO.
#[inline(always)]
fn on_deadline_interrupt() {
    match supervisor_timer::take_event() {
        supervisor_timer::TickEvent::Tick => NVIC::pend(interrupt::SDIO),
        supervisor_timer::TickEvent::DeadlineMissed => missed(),
        supervisor_timer::TickEvent::None => {}
    }
}

#[cfg(feature = "vb4")]
#[interrupt]
fn TIM3() {
    on_deadline_interrupt();
}

#[cfg(not(feature = "vb4"))]
#[interrupt]
fn TIM4() {
    on_deadline_interrupt();
}

#[interrupt]
fn SDIO() {
    TICK.signal(());
}

#[cfg(any(feature = "meb1", feature = "mb3"))]
#[interrupt]
fn SPI4() {
    // SAFETY: only this vector runs the executor on the STM32F412.
    unsafe { EXECUTOR.on_interrupt() }
}

#[cfg(not(any(feature = "meb1", feature = "mb3")))]
#[interrupt]
fn SPI3() {
    // SAFETY: only this vector runs the executor on the GD32 boards.
    unsafe { EXECUTOR.on_interrupt() }
}
