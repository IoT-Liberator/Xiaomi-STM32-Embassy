//! Independent one-pulse supervisor deadline timer. The interrupt in
//! `drivers/deadline.rs` reads these events. Reload calculation and the
//! rearming policy live in `crates/purifier-core/src/deadline.rs`.
// The OLED boards route TIM4 to the fan gate except the 4 Pro, which uses TIM3.
#[cfg(feature = "vb4")]
use embassy_stm32::{pac::TIM3 as TIMER, peripherals::TIM3 as TimerInstance};
#[cfg(all(feature = "hal", not(feature = "vb4")))]
use embassy_stm32::{pac::TIM4 as TIMER, peripherals::TIM4 as TimerInstance};
/// Supervisor timer kernel clock (APB1 timers).
#[cfg(feature = "ports")]
pub const SUP_TIMER_HZ: u32 = crate::clocks::CLOCKS.timer;
/// Supervisor timer kernel clock (APB1 timers).
#[cfg(not(feature = "ports"))]
pub const SUP_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;
pub use purifier_core::deadline::*;
#[cfg(feature = "hal")]
struct TimerHw;
#[cfg(feature = "hal")]
impl DeadlineHw for TimerHw {
    fn status(&mut self) -> Status {
        let sr = TIMER.sr().read();
        Status {
            update: sr.uif(),
            compare: sr.ccif(0),
            counting: TIMER.cr1().read().cen(),
        }
    }
    fn clear_compare(&mut self) {
        // SR flags are rc_w0: writing 1 leaves a flag alone. Only CC1IF is written as 0, so an
        // update (deadline) flag raised since `status` was read can never be cleared here.
        let mut keep_all_but_compare = embassy_stm32::pac::timer::regs::SrGp16(u32::MAX);
        keep_all_but_compare.set_ccif(0, false);
        TIMER.sr().write_value(keep_all_but_compare);
    }
    fn restart_count(&mut self) {
        TIMER.cnt().write(|w| w.set_cnt(0));
    }
    fn enable(&mut self) {
        TIMER.cr1().modify(|w| w.set_cen(true));
    }
}
/// Exclusive owner of the deadline timer.
#[cfg(feature = "hal")]
pub struct SupervisorTimer {
    deadline: Deadline<TimerHw>,
}
#[cfg(feature = "hal")]
impl SupervisorTimer {
    /// Configure the timer without arming it.
    pub fn new(tim: embassy_stm32::Peri<'static, TimerInstance>) -> Self {
        let timer = embassy_stm32::timer::low_level::Timer::new(tim);
        core::mem::forget(timer);
        use embassy_stm32::pac::timer::vals::{Mms, Urs};
        let tim = TIMER;
        let reload = Reload::for_clock(SUP_TIMER_HZ).unwrap();
        // One-pulse: the counter stops by itself at the deadline (the update event clears CEN).
        // Only a counter overflow raises the update flag, so the `UG` below cannot fake a miss.
        tim.cr1().write(|w| {
            w.set_opm(true);
            w.set_urs(Urs::COUNTER_ONLY);
        });
        tim.psc().write_value(reload.psc);
        tim.arr().write(|w| w.set_arr(reload.arr));
        tim.ccr(0).write(|w| w.set_ccr(reload.ccr));
        tim.egr().write(|w| w.set_ug(true));
        tim.sr()
            .write_value(embassy_stm32::pac::timer::regs::SrGp16(0));
        // TRGO follows the counter-enable bit: the fan timer counts only while it is high.
        tim.cr2().write(|w| w.set_mms(Mms::ENABLE));
        // Update = deadline missed, compare 1 = periodic supervisor tick.
        tim.dier().write(|w| {
            w.set_uie(true);
            w.set_ccie(0, true);
        });
        Self {
            deadline: Deadline::new(TimerHw),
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
    classify(&mut TimerHw)
}
/// After a deadline missed while a debugger holds the core (`debug_halt::debugger_attached`):
/// clear the deadline flag and start the count again. The one-pulse counter stopped itself at
/// the deadline, which also stopped the fan clock gated by it; both run again from here.
#[cfg(feature = "hal")]
pub fn recover_debug_halt() {
    super::debug_halt::freeze_supervisor_timers_on_halt();
    let tim = TIMER;
    // rc_w0: only UIF is written 0, the compare flag is left for the tick.
    let mut keep_all_but_update = embassy_stm32::pac::timer::regs::SrGp16(u32::MAX);
    keep_all_but_update.set_uif(false);
    tim.sr().write_value(keep_all_but_update);
    TimerHw.restart_count();
    TimerHw.enable();
}
