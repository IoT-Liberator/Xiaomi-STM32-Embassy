//! One PWM output per buzzer. The timer measures each note and pause
//! independently of task scheduling. The Elite also strikes a chime
//! with a separate GPIO pulse.
//! The selected pin map supplies the tone route through `board/pinout.rs`.
use super::pwm;
use crate::board::wiring::{BUZZER_CHANNEL as CHANNEL, BUZZER_TIMER as TIMER};
use embassy_stm32::pac;

#[cfg(fixed_buzzer_gate)]
mod fixed;
#[cfg(fixed_buzzer_gate)]
pub use fixed::Buzzer;
mod sequence;
pub(crate) use sequence::silence;
#[cfg(not(fixed_buzzer_gate))]
pub(crate) use sequence::{init, play};

// All routed PWM timers run at the board timer kernel rate.
use crate::clocks::CLOCKS;

// Keeping the full timer clock on the fixed tone reproduces its exact period.
#[cfg(fixed_buzzer_gate)]
const COUNTER_HZ: u32 = CLOCKS.timer;
#[cfg(not(fixed_buzzer_gate))]
const COUNTER_HZ: u32 = 1_000_000;

fn configure() {
    #[cfg(tone_timer = "14")]
    pac::RCC.apb1enr().modify(|w| w.set_tim14en(true));
    #[cfg(not(tone_timer = "14"))]
    pac::RCC.apb2enr().modify(|w| w.set_tim8en(true));

    #[cfg(fixed_buzzer_gate)]
    {
        TIMER.cr1().write(|_| {});
        TIMER.dier().write(|_| {});
    }
    TIMER.psc().write_value(CLOCKS.prescaler(COUNTER_HZ));

    #[cfg(fixed_buzzer_gate)]
    {
        load(fixed::PERIOD, false);
        pwm::channel!(TIMER, CHANNEL, write);
        #[cfg(not(tone_timer = "14"))]
        TIMER.bdtr().write(|w| w.set_moe(true));
    }
    #[cfg(not(fixed_buzzer_gate))]
    {
        pwm::channel!(TIMER, CHANNEL, modify);
        #[cfg(not(tone_timer = "14"))]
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
