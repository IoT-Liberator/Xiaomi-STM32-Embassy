//! Independent one-pulse supervisor deadline timer.
/// TIM4 kernel clock (APB1 timers).
pub const SUP_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;
pub use purifier_core::deadline::*;
#[cfg(feature = "hal")]
struct Tim4Hw;
#[cfg(feature = "hal")]
impl DeadlineHw for Tim4Hw {
    fn status(&mut self) -> Status {
        let sr = embassy_stm32::pac::TIM4.sr().read();
        Status {
            update: sr.uif(),
            compare: sr.ccif(0),
            counting: embassy_stm32::pac::TIM4.cr1().read().cen(),
        }
    }
    fn clear_compare(&mut self) {
        // SR flags are rc_w0: writing 1 leaves a flag alone. Only CC1IF is written as 0, so an
        // update (deadline) flag raised since `status` was read can never be cleared here.
        let mut keep_all_but_compare = embassy_stm32::pac::timer::regs::SrGp16(u32::MAX);
        keep_all_but_compare.set_ccif(0, false);
        embassy_stm32::pac::TIM4
            .sr()
            .write_value(keep_all_but_compare);
    }
    fn restart_count(&mut self) {
        let tim = embassy_stm32::pac::TIM4;
        tim.cnt()
            .write_value(embassy_stm32::pac::timer::regs::CntCore(0));
        // Kept from the Renode simulation, which re-armed the compare only when CCR1 was written after CNT;
        // harmless on hardware.
        let ccr = tim.ccr(0).read();
        tim.ccr(0).write_value(ccr);
    }
    fn enable(&mut self) {
        embassy_stm32::pac::TIM4.cr1().modify(|w| w.set_cen(true));
    }
}
/// PAC-backed TIM4 owner.
#[cfg(feature = "hal")]
pub struct SupTick {
    deadline: Deadline<Tim4Hw>,
}
#[cfg(feature = "hal")]
impl SupTick {
    /// Configure but do not arm TIM4.
    pub fn new(tim: embassy_stm32::Peri<'static, embassy_stm32::peripherals::TIM4>) -> Self {
        let timer = embassy_stm32::timer::low_level::Timer::new(tim);
        core::mem::forget(timer);
        use embassy_stm32::pac::timer::vals::{Mms, Urs};
        let tim = embassy_stm32::pac::TIM4;
        let reload = Reload::for_clock(SUP_TIMER_HZ).unwrap();
        // One-pulse: the counter stops by itself at the deadline (the update event clears CEN).
        // Only a counter overflow raises the update flag, so the `UG` below cannot fake a miss.
        tim.cr1().write(|w| {
            w.set_opm(true);
            w.set_urs(Urs::COUNTER_ONLY);
        });
        tim.psc().write_value(reload.psc);
        tim.arr()
            .write_value(embassy_stm32::pac::timer::regs::ArrCore(reload.arr.into()));
        tim.ccr(0)
            .write_value(embassy_stm32::pac::timer::regs::Ccr1ch(reload.ccr.into()));
        tim.egr().write(|w| w.set_ug(true));
        tim.sr()
            .write_value(embassy_stm32::pac::timer::regs::SrGp16(0));
        // TRGO follows the counter-enable bit: TIM5 is gated by it (see `fan_clock`).
        tim.cr2().write(|w| w.set_mms(Mms::ENABLE));
        // Update = deadline missed, compare 1 = periodic supervisor tick.
        tim.dier().write(|w| {
            w.set_uie(true);
            w.set_ccie(0, true);
        });
        Self {
            deadline: Deadline::new(Tim4Hw),
        }
    }
    /// Feed the deadline.
    pub fn feed(&mut self) -> Result<(), DeadlineMissed> {
        self.deadline.feed()
    }
}
/// Classify a pending interrupt, leaving a deadline miss latched.
#[cfg(feature = "hal")]
pub fn take_event() -> TickEvent {
    classify(&mut Tim4Hw)
}
/// After a deadline missed while a debugger holds the core (`debug_halt::debugger_attached`):
/// clear the deadline flag and start the count again. The one-pulse counter stopped itself at
/// the deadline, which also stopped the fan clock gated by it; both run again from here.
#[cfg(feature = "hal")]
pub fn recover_debug_halt() {
    crate::debug_halt::freeze_supervisor_timers_on_halt();
    let tim = embassy_stm32::pac::TIM4;
    // rc_w0: only UIF is written 0, the compare flag is left for the tick.
    let mut keep_all_but_update = embassy_stm32::pac::timer::regs::SrGp16(u32::MAX);
    keep_all_but_update.set_uif(false);
    tim.sr().write_value(keep_all_but_update);
    Tim4Hw.restart_count();
    Tim4Hw.enable();
}
/// Simulation mutant: feed from tick handler.
#[cfg(all(feature = "hal", feature = "mutant-deadline-fed-by-tick"))]
pub fn feed_from_tick() {
    Tim4Hw.restart_count();
}
/// Simulation mutant: mask update interrupts.
#[cfg(all(feature = "hal", feature = "mutant-deadline-irq-ignored"))]
pub fn ignore_deadline_irq() {
    embassy_stm32::pac::TIM4.dier().modify(|w| w.set_uie(false));
}
