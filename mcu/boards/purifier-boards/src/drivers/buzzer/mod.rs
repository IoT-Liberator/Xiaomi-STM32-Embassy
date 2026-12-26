//! One PWM output per buzzer. The 3H gates a fixed pitch from its task
//! (fixed.rs). The other boards count timer periods for each note and pause
//! (sequence.rs). The Elite also strikes a chime with a separate GPIO pulse.
use super::pwm;
use embassy_stm32::pac;

#[cfg(feature = "mb3")]
mod fixed;
#[cfg(feature = "mb3")]
pub use fixed::{Buzzer, emergency_silence};

#[cfg(feature = "ports")]
mod sequence;
#[cfg(feature = "ports")]
pub(crate) use sequence::{init, play, silence};

// TIM14 CH1 on Elite, TIM8 CH4 (PC9) on 4 Pro and TIM8 CH3 elsewhere.
// PB14 on the 4 Pro enables the circuit independently of the tone pin.
#[cfg(not(feature = "meb1"))]
use pac::TIM8 as TIMER;
#[cfg(feature = "meb1")]
use pac::TIM14 as TIMER;
const CHANNEL: usize = if cfg!(feature = "meb1") {
    0
} else if cfg!(feature = "vb4") {
    3
} else {
    2
};

#[cfg(feature = "meb1")]
const CLOCK: u32 = crate::clocks::CLOCKS.timer;
#[cfg(all(feature = "ports", not(feature = "meb1")))]
const CLOCK: u32 = crate::clocks::CLOCKS.sys;
#[cfg(feature = "mb3")]
const CLOCK: u32 = crate::clocks::APB2_TIMER_HZ;

// Keeping the full timer clock on the fixed tone reproduces its exact period.
#[cfg(feature = "mb3")]
const COUNTER_HZ: u32 = CLOCK;
#[cfg(feature = "ports")]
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
    #[cfg(feature = "ports")]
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
