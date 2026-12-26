//! 3H edge capture. Keep EXTI armed during each supervisor step.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use embassy_stm32::{exti::ExtiInput, interrupt, mode::Blocking, pac};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

pub(super) type Line = ExtiInput<'static, Blocking>;
static OPENED: AtomicBool = AtomicBool::new(false);
static PULSES: AtomicU32 = AtomicU32::new(0);

static TOUCH: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// PC7 touch input, the only line owned by EXTI9_5 on the 3H.
pub struct TouchInput(pub(super) Line);

impl TouchInput {
    /// Wait for a controller notification, including one received during a read.
    pub async fn wait_for_rising_edge(&mut self) {
        self.0.enable_interrupt();
        TOUCH.wait().await;
    }
}

// The generic asynchronous EXTI handler masks and clears all pending GPIO
// lines. Leave EXTI0 (tach) and EXTI4 (door) for their own handlers even if
// either is pending at the same time. Rearm PC7 only when the task can read.
#[interrupt]
fn EXTI9_5() {
    const PC7: u32 = 1 << 7;
    if pac::EXTI.pr(0).read().0 & PC7 != 0 {
        pac::EXTI.imr(0).modify(|w| w.0 &= !PC7);
        pac::EXTI.pr(0).write(|w| w.0 = PC7);
        TOUCH.signal(());
    }
}

/// PB4, with a latch for pulses shorter than a supervisor period.
pub struct DoorInput {
    pub(super) door: Line,
    // Keep PA0 configured for the lifetime of the motor task.
    pub(super) _tach: Line,
}

impl DoorInput {
    /// Consume the latched edge and sample the current contact.
    pub fn is_high(&self) -> bool {
        OPENED.swap(false, Relaxed) || self.door.is_high()
    }
}

/// Rising edges since the last speed sample.
pub fn take_pulses() -> u32 {
    PULSES.swap(0, Relaxed)
}

pub(super) fn inhibited() -> bool {
    OPENED.load(Relaxed) || pac::GPIOB.idr().read().0 & (1 << 4) != 0
}

#[interrupt]
fn EXTI4() {
    pac::EXTI.pr(0).write(|w| w.0 = 1 << 4);
    OPENED.store(true, Relaxed);
    super::fan_clock::stop_timer();
}

#[interrupt]
fn EXTI0() {
    pac::EXTI.pr(0).write(|w| w.0 = 1);
    PULSES.fetch_add(1, Relaxed);
}
