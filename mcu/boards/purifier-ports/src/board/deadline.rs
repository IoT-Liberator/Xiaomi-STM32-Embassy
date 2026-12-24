//! 4 Pro has TIM4 occupied by PWM. TIM3 is an independent one-pulse
//! deadline for the emulator. Only its IRQ performs a stop: there is no
//! verified hardware trigger route and no protection against PRIMASK.
use crate::timing::PRO_DEADLINE;
use core::sync::atomic::{AtomicBool, Ordering};
use cortex_m::peripheral::NVIC;
use embassy_stm32::{Peri, interrupt, pac, peripherals, timer::low_level::Timer};
use purifier_core::deadline::{Deadline, DeadlineHw, Status};

static MISSED: AtomicBool = AtomicBool::new(false);

pub(super) struct Tim3 {
    _timer: Timer<'static, peripherals::TIM3>,
}

pub(super) fn new(tim: Peri<'static, peripherals::TIM3>) -> Deadline<Tim3> {
    let hw = Tim3 {
        _timer: Timer::new(tim),
    };
    let tim = pac::TIM3;
    tim.cr1().write(|w| {
        w.set_opm(true);
        w.set_urs(pac::timer::vals::Urs::COUNTER_ONLY);
    });
    let (psc, arr) = PRO_DEADLINE;
    tim.psc().write_value(psc);
    tim.arr().write(|w| w.set_arr(arr));
    tim.egr().write(|w| w.set_ug(true));
    tim.sr().write_value(pac::timer::regs::SrGp16(0));
    tim.dier().write(|w| w.set_uie(true));
    NVIC::unpend(interrupt::TIM3);
    // SAFETY: TIM3 is owned by this binding. Its handler below only
    // touches the timer, the independent stop and atomic state.
    unsafe { NVIC::unmask(interrupt::TIM3) };
    Deadline::new(hw)
}

impl DeadlineHw for Tim3 {
    fn status(&mut self) -> Status {
        Status {
            counting: pac::TIM3.cr1().read().cen(),
            update: pac::TIM3.sr().read().uif() || missed(),
            compare: false,
        }
    }

    fn clear_compare(&mut self) {} // No compare interrupt on this port.

    fn restart_count(&mut self) {
        pac::TIM3.cnt().write(|w| w.set_cnt(0));
    }

    fn enable(&mut self) {
        pac::TIM3.cr1().modify(|w| w.set_cen(true));
    }
}

pub(super) fn missed() -> bool {
    MISSED.load(Ordering::Relaxed)
}

pub(super) fn trip() {
    MISSED.store(true, Ordering::Relaxed);
    super::emergency_stop();
    super::start::note_stop(3);
    // Keep UIF latched. Even a late supervisor step must never restart PWM.
    pac::TIM3.dier().write(|w| w.set_uie(false));
}

#[interrupt]
fn TIM3() {
    if pac::TIM3.sr().read().uif() {
        trip();
    }
}
