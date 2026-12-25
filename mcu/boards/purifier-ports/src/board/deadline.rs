//! An independent one-pulse deadline: TIM3 on the 4 Pro, whose fan has TIM4, and
//! TIM4 on the others. Its interrupt ends the run: the fan stops and the controller
//! resets, also if the main loop is only late. There is no verified hardware trigger
//! route and no protection against PRIMASK: that is left to the watchdog.
use super::clocks::clocks;
use cortex_m::peripheral::NVIC;
use embassy_stm32::{Peri, interrupt, pac, timer::low_level::Timer};
use purifier_core::deadline::{Deadline, DeadlineHw, Status};

use embassy_stm32::peripherals::{TIM3, TIM4};

/// TIM3 or TIM4, whichever the fan leaves free.
pub(super) enum Free {
    #[cfg_attr(feature = "f412", allow(dead_code))]
    Three(Peri<'static, TIM3>),
    Four(Peri<'static, TIM4>),
}

fn third() -> bool {
    super::identify::kind() == super::Kind::Vb4
}

fn timer() -> pac::timer::TimGp16 {
    if third() { pac::TIM3 } else { pac::TIM4 }
}

enum Owned {
    Three { _timer: Timer<'static, TIM3> },
    Four { _timer: Timer<'static, TIM4> },
}

pub(super) struct DeadlineTimer {
    _timer: Owned,
}

pub(super) fn new(tim: Free) -> Deadline<DeadlineTimer> {
    let hw = DeadlineTimer {
        _timer: match tim {
            Free::Three(t) => Owned::Three {
                _timer: Timer::new(t),
            },
            Free::Four(t) => Owned::Four {
                _timer: Timer::new(t),
            },
        },
    };
    let line = if third() {
        interrupt::TIM3
    } else {
        interrupt::TIM4
    };
    timer().cr1().write(|w| {
        w.set_opm(true);
        w.set_urs(pac::timer::vals::Urs::COUNTER_ONLY);
    });
    // Seen from outside as long as it counts, see `fan`.
    #[cfg(feature = "f412")]
    timer()
        .cr2()
        .write(|w| w.set_mms(pac::timer::vals::Mms::ENABLE));
    // A debugger that halts the core stops the deadline, the time and the watchdog too.
    // Without one these bits change nothing.
    #[cfg(feature = "f412")]
    pac::DBGMCU.apb1fzr().modify(|w| {
        w.set_tim4(true);
        w.set_tim5(true);
        w.set_iwdg(true);
    });
    let (psc, arr) = clocks().deadline();
    timer().psc().write_value(psc);
    timer().arr().write(|w| w.set_arr(arr));
    timer().egr().write(|w| w.set_ug(true));
    timer().sr().write_value(pac::timer::regs::SrGp16(0));
    timer().dier().write(|w| w.set_uie(true));
    NVIC::unpend(line);
    // SAFETY: the timer is owned by this binding. Its handler below reads the timer
    // or does not return.
    unsafe { NVIC::unmask(line) };
    Deadline::new(hw)
}

impl DeadlineHw for DeadlineTimer {
    fn status(&mut self) -> Status {
        Status {
            counting: timer().cr1().read().cen(),
            update: timer().sr().read().uif(),
            compare: false,
        }
    }

    fn clear_compare(&mut self) {} // No compare interrupt on this port.

    fn restart_count(&mut self) {
        timer().cnt().write(|w| w.set_cnt(0));
    }

    fn enable(&mut self) {
        timer().cr1().modify(|w| w.set_cen(true));
    }
}

/// A step of the main loop is done, or a part of a long one. Together the steps between
/// two drives may take longer than the deadline, each of them must not.
pub(super) fn alive() {
    cortex_m::interrupt::free(|_| {
        if timer().sr().read().uif() {
            trip();
        }
        if timer().cr1().read().cen() {
            timer().cnt().write(|w| w.set_cnt(0));
        }
    });
}

/// The main loop did not come round in time.
pub(super) fn trip() -> ! {
    super::start::fault(purifier_core::boot::why::DEADLINE)
}

/// The other timer is the fan's or a light's and never asks for an interrupt. So this
/// needs no board, also for a request that was left behind before the start.
fn expired(timer: pac::timer::TimGp16) {
    if timer.dier().read().uie() && timer.sr().read().uif() {
        trip();
    }
}

#[cfg(not(feature = "f412"))]
super::interrupts::handlers! { TIM3 => expired(pac::TIM3); }

super::interrupts::handlers! { TIM4 => expired(pac::TIM4); }
