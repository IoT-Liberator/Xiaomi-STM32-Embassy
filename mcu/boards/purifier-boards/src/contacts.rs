//! 3H edge capture. Keep EXTI armed during each supervisor step.
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use embassy_stm32::{exti::ExtiInput, interrupt, mode::Blocking, pac};

pub(super) type Line = ExtiInput<'static, Blocking>;
static OPENED: AtomicBool = AtomicBool::new(false);
static PULSES: AtomicU32 = AtomicU32::new(0);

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
