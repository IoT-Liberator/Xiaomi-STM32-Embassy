//! Independent one-pulse supervisor deadline timer.
/// TIM4 kernel clock (APB1 timers).
pub const SUP_TIMER_HZ: u32 = crate::clocks::APB1_TIMER_HZ;
/// Supervisor polling period in milliseconds.
pub const SUPERVISOR_PERIOD_MS: u32 = 5;
/// S1 bound is 50 ms; drive is removed at most this long after the last completed supervisor step.
pub const SUPERVISOR_DEADLINE_MS: u32 = 20;
/// Timer ticks per millisecond (10 µs tick).
const TICKS_PER_MS: u32 = 100;
/// Timer register values.
#[derive(Debug, PartialEq, Eq)]
pub struct Reload {
    /// Prescaler.
    pub psc: u16,
    /// Deadline.
    pub arr: u16,
    /// Tick compare.
    pub ccr: u16,
}
impl Reload {
    /// Calculate values for a 10 microsecond timer tick.
    #[must_use]
    pub const fn for_clock(timer_hz: u32) -> Option<Self> {
        if timer_hz == 0 || !timer_hz.is_multiple_of(100_000) || timer_hz / 100_000 > 65_536 {
            return None;
        }
        Some(Self {
            psc: (timer_hz / 100_000 - 1) as u16,
            arr: (SUPERVISOR_DEADLINE_MS * TICKS_PER_MS - 1) as u16,
            ccr: (SUPERVISOR_PERIOD_MS * TICKS_PER_MS - 1) as u16,
        })
    }
}
/// Timer status snapshot.
#[derive(Default)]
pub struct Status {
    /// Deadline update flag.
    pub update: bool,
    /// Tick compare flag.
    pub compare: bool,
    /// Counter enabled.
    pub counting: bool,
}
/// Operations needed by the deadline logic.
pub trait DeadlineHw {
    /// Read status.
    fn status(&mut self) -> Status;
    /// Clear only compare.
    fn clear_compare(&mut self);
    /// Restart the count.
    fn restart_count(&mut self);
    /// Enable the counter.
    fn enable(&mut self);
}
/// Latched deadline failure.
#[derive(Debug, PartialEq, Eq)]
pub struct DeadlineMissed;
/// Deadline owner.
pub struct Deadline<H: DeadlineHw> {
    hw: H,
    armed: bool,
}
impl<H: DeadlineHw> Deadline<H> {
    /// Construct an unarmed deadline.
    pub fn new(hw: H) -> Self {
        Self { hw, armed: false }
    }
    /// Feed only if the previous deadline has not elapsed.
    pub fn feed(&mut self) -> Result<(), DeadlineMissed> {
        if self.armed {
            let status = self.hw.status();
            if status.update || !status.counting {
                return Err(DeadlineMissed);
            }
        }
        self.hw.restart_count();
        if !self.armed {
            self.hw.enable();
            self.armed = true;
        }
        Ok(())
    }
}
/// Interrupt event.
#[derive(Debug, PartialEq, Eq)]
pub enum TickEvent {
    /// No event.
    None,
    /// Periodic tick.
    Tick,
    /// Deadline elapsed.
    DeadlineMissed,
}
#[cfg(any(feature = "hal", test))]
fn classify<H: DeadlineHw>(hw: &mut H) -> TickEvent {
    let status = hw.status();
    if status.update {
        TickEvent::DeadlineMissed
    } else if status.compare {
        hw.clear_compare();
        TickEvent::Tick
    } else {
        TickEvent::None
    }
}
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
        // Renode 1.16.1 re-arms compare only when CCR1 is written after CNT; harmless on hardware.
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
#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{vec, vec::Vec};
    #[derive(Default)]
    struct Mock {
        status: Status,
        calls: Vec<&'static str>,
    }
    impl DeadlineHw for Mock {
        fn status(&mut self) -> Status {
            Status {
                update: self.status.update,
                compare: self.status.compare,
                counting: self.status.counting,
            }
        }
        fn clear_compare(&mut self) {
            self.calls.push("clear");
            self.status.compare = false;
        }
        fn restart_count(&mut self) {
            self.calls.push("restart");
        }
        fn enable(&mut self) {
            self.calls.push("enable");
        }
    }
    #[test]
    fn reload_bounds() {
        assert_eq!(
            Reload::for_clock(SUP_TIMER_HZ),
            Some(Reload {
                psc: 559,
                arr: 1999,
                ccr: 499
            })
        );
        assert_eq!(Reload::for_clock(0), None);
        assert_eq!(Reload::for_clock(100_001), None);
    }
    #[test]
    fn feeds_and_latched_misses() {
        let mut d = Deadline::new(Mock::default());
        assert_eq!(d.feed(), Ok(()));
        assert_eq!(d.hw.calls, vec!["restart", "enable"]);
        d.hw.calls.clear();
        d.hw.status.counting = true;
        assert_eq!(d.feed(), Ok(()));
        assert_eq!(d.hw.calls, vec!["restart"]);
        d.hw.calls.clear();
        d.hw.status.update = true;
        assert_eq!(d.feed(), Err(DeadlineMissed));
        assert!(d.hw.calls.is_empty());
        d.hw.status.update = false;
        d.hw.status.counting = false;
        assert_eq!(d.feed(), Err(DeadlineMissed));
        assert!(d.hw.calls.is_empty());
    }
    #[test]
    fn classify_prefers_update_and_clears_only_compare() {
        let mut hw = Mock::default();
        hw.status.update = true;
        hw.status.compare = true;
        assert_eq!(classify(&mut hw), TickEvent::DeadlineMissed);
        assert!(hw.calls.is_empty());
        hw.status.update = false;
        assert_eq!(classify(&mut hw), TickEvent::Tick);
        assert_eq!(hw.calls, vec!["clear"]);
        assert_eq!(classify(&mut hw), TickEvent::None);
    }
}
