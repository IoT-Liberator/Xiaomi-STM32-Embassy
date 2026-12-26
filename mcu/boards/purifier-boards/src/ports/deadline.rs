//! Motor scheduling on the unused SPI vector. Only the deadline handler runs
//! above BASEPRI, so the intermediate SDIO interrupt does the actual wake-up.
use crate::{critical, debug_halt, sup_tick};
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
pub(super) static TICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Set priorities after all drivers have claimed their lines, before unmasking
/// interrupts. The returned spawner is reserved for the motor task.
pub fn start_motor_executor() -> SendSpawner {
    use interrupt::typelevel as irq;
    debug_halt::freeze_supervisor_timers_on_halt();
    critical::lower_all_interrupts();
    #[cfg(feature = "vb4")]
    irq::TIM3::set_priority(critical::UNMASKED);
    #[cfg(not(feature = "vb4"))]
    irq::TIM4::set_priority(critical::UNMASKED);
    irq::SDIO::set_priority(Priority::P5);
    irq::USART1::set_priority(Priority::P7);
    irq::USART2::set_priority(Priority::P7);
    #[cfg(not(feature = "meb1"))]
    irq::UART4::set_priority(Priority::P7);
    #[cfg(feature = "meb1")]
    irq::SPI4::set_priority(Priority::P6);
    #[cfg(not(feature = "meb1"))]
    irq::SPI3::set_priority(Priority::P6);
    NVIC::unpend(DEADLINE);
    NVIC::unpend(interrupt::SDIO);
    // SAFETY: timer and signal are initialized, both handlers are below.
    unsafe {
        NVIC::unmask(DEADLINE);
        NVIC::unmask(interrupt::SDIO);
    }
    #[cfg(feature = "meb1")]
    let line = interrupt::SPI4;
    #[cfg(not(feature = "meb1"))]
    let line = interrupt::SPI3;
    EXECUTOR.start(line)
}

pub(super) fn missed() {
    if debug_halt::debugger_attached() {
        sup_tick::recover_debug_halt();
    } else {
        super::start::fault(purifier_core::boot::why::DEADLINE);
    }
}

fn tick() {
    match sup_tick::take_event() {
        sup_tick::TickEvent::Tick => NVIC::pend(interrupt::SDIO),
        sup_tick::TickEvent::DeadlineMissed => missed(),
        sup_tick::TickEvent::None => {}
    }
}

#[cfg(feature = "vb4")]
#[interrupt]
fn TIM3() {
    tick();
}

#[cfg(not(feature = "vb4"))]
#[interrupt]
fn TIM4() {
    tick();
}

#[interrupt]
fn SDIO() {
    TICK.signal(());
}

#[cfg(feature = "meb1")]
#[interrupt]
fn SPI4() {
    // SAFETY: only this vector runs the executor on Elite.
    unsafe { EXECUTOR.on_interrupt() }
}

#[cfg(not(feature = "meb1"))]
#[interrupt]
fn SPI3() {
    // SAFETY: only this vector runs the executor on the GD32 boards.
    unsafe { EXECUTOR.on_interrupt() }
}
