//! One PWM output per buzzer. The 3H gates a fixed pitch from its task
//! (fixed.rs). The other boards count timer periods for each note and pause
//! (sequence.rs). The Elite also strikes a chime with a separate GPIO pulse.
//! The selected pin map supplies the tone route through `board/pinout.rs`.
use super::pwm;
use crate::board::wiring::{BUZZER_CHANNEL as CHANNEL, BUZZER_TIMER as TIMER};
use embassy_stm32::pac;

#[cfg(feature = "mb3")]
mod fixed;
#[cfg(feature = "mb3")]
pub use fixed::Buzzer;
#[cfg(feature = "mb3")]
pub(crate) use fixed::silence;

#[cfg(feature = "polled-io")]
mod sequence;
#[cfg(feature = "polled-io")]
pub(crate) use sequence::{init, play, silence};

#[cfg(feature = "meb1")]
const CLOCK: u32 = crate::clocks::CLOCKS.timer;
#[cfg(all(feature = "polled-io", not(feature = "meb1")))]
const CLOCK: u32 = crate::clocks::CLOCKS.sys;
#[cfg(feature = "mb3")]
const CLOCK: u32 = crate::clocks::APB2_TIMER_HZ;

// Keeping the full timer clock on the fixed tone reproduces its exact period.
#[cfg(feature = "mb3")]
const COUNTER_HZ: u32 = CLOCK;
#[cfg(feature = "polled-io")]
const COUNTER_HZ: u32 = 1_000_000;

fn configure() {
    #[cfg(feature = "meb1")]
    pac::RCC.apb1enr().modify(|w| w.set_tim14en(true));
    #[cfg(not(feature = "meb1"))]
    pac::RCC.apb2enr().modify(|w| w.set_tim8en(true));

    #[cfg(feature = "mb3")]
    {
        TIMER.cr1().write(|_| {});
        TIMER.dier().write(|_| {});
    }
    TIMER.psc().write_value((CLOCK / COUNTER_HZ - 1) as u16);

    #[cfg(feature = "mb3")]
    {
        load(fixed::PERIOD, false);
        pwm::channel!(TIMER, CHANNEL, write);
        TIMER.bdtr().write(|w| w.set_moe(true));
    }
    #[cfg(feature = "polled-io")]
    {
        pwm::channel!(TIMER, CHANNEL, modify);
        #[cfg(not(feature = "meb1"))]
        TIMER.bdtr().modify(|w| w.set_moe(true));
    }
}

fn load(period: u32, sounds: bool) {
    TIMER.arr().write(|w| w.set_arr((period - 1) as u16));
    output(period, sounds);
}

#[inline(always)]
fn output(period: u32, sounds: bool) {
    let high = if sounds { period / 2 } else { 0 };
    TIMER.ccr(CHANNEL).write(|w| w.set_ccr(high as u16));
}
