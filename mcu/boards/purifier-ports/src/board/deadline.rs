//! An independent one-pulse deadline: TIM3 on the 4 Pro, whose fan has TIM4, and
//! TIM4 on the others. Its interrupt ends the run: the fan stops and the controller
//! resets, also if the main loop is only late. There is no verified hardware trigger
//! route and no protection against PRIMASK: that is left to the watchdog.
use super::clocks::CLOCKS;
use cortex_m::peripheral::NVIC;
use embassy_stm32::{Peri, interrupt, pac, timer::low_level::Timer};
use purifier_core::deadline::{Deadline, DeadlineHw, Status};

#[cfg(feature = "vb4")]
use embassy_stm32::{interrupt::TIM3 as LINE, pac::TIM3 as TIMER, peripherals::TIM3 as Tim};
#[cfg(not(feature = "vb4"))]
use embassy_stm32::{interrupt::TIM4 as LINE, pac::TIM4 as TIMER, peripherals::TIM4 as Tim};

pub(super) struct DeadlineTimer {
    _timer: Timer<'static, Tim>,
}

pub(super) fn new(tim: Peri<'static, Tim>) -> Deadline<DeadlineTimer> {
    let hw = DeadlineTimer {
        _timer: Timer::new(tim),
    };
    TIMER.cr1().write(|w| {
        w.set_opm(true);
        w.set_urs(pac::timer::vals::Urs::COUNTER_ONLY);
    });
    let (psc, arr) = CLOCKS.deadline();
    TIMER.psc().write_value(psc);
    TIMER.arr().write(|w| w.set_arr(arr));
    TIMER.egr().write(|w| w.set_ug(true));
    TIMER.sr().write_value(pac::timer::regs::SrGp16(0));
    TIMER.dier().write(|w| w.set_uie(true));
    NVIC::unpend(LINE);
    // SAFETY: the timer is owned by this binding. Its handler below reads the timer
    // or does not return.
    unsafe { NVIC::unmask(LINE) };
    Deadline::new(hw)
}

impl DeadlineHw for DeadlineTimer {
    fn status(&mut self) -> Status {
        Status {
            counting: TIMER.cr1().read().cen(),
            update: TIMER.sr().read().uif(),
            compare: false,
        }
    }

    fn clear_compare(&mut self) {} // No compare interrupt on this port.

    fn restart_count(&mut self) {
        TIMER.cnt().write(|w| w.set_cnt(0));
    }

    fn enable(&mut self) {
        TIMER.cr1().modify(|w| w.set_cen(true));
    }
}

/// A step of the main loop is done, or a part of a long one. Together the steps between
/// two drives may take longer than the deadline, each of them must not.
pub(super) fn alive() {
    cortex_m::interrupt::free(|_| {
        if TIMER.sr().read().uif() {
            trip();
        }
        if TIMER.cr1().read().cen() {
            TIMER.cnt().write(|w| w.set_cnt(0));
        }
    });
}

/// The main loop did not come round in time.
pub(super) fn trip() -> ! {
    super::start::fault(purifier_core::boot::why::DEADLINE)
}

fn expired() {
    if TIMER.sr().read().uif() {
        trip();
    }
}

#[cfg(feature = "vb4")]
#[interrupt]
fn TIM3() {
    expired();
}

#[cfg(not(feature = "vb4"))]
#[interrupt]
fn TIM4() {
    expired();
}
