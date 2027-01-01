//! One PWM output per buzzer. The 3H gates a fixed pitch from its task
//! (fixed.rs). The other boards count timer periods for each note and pause
//! (sequence.rs). The Elite also strikes a chime with a separate GPIO pulse.
//! The selected pin map supplies the tone route through `board/pinout.rs`.
use super::pwm;
use crate::board::wiring::{BUZZER_CHANNEL as CHANNEL, BUZZER_TIMER as TIMER};
use embassy_stm32::pac;

#[cfg(not(feature = "note-sequencer"))]
mod fixed;
#[cfg(not(feature = "note-sequencer"))]
pub use fixed::Buzzer;
#[cfg(not(feature = "note-sequencer"))]
pub(crate) use fixed::silence;

#[cfg(feature = "note-sequencer")]
mod sequence;
#[cfg(feature = "note-sequencer")]
pub(crate) use sequence::{init, play, silence};

// All routed PWM timers run at the board timer kernel rate.
use crate::clocks::CLOCKS;

// Keeping the full timer clock on the fixed tone reproduces its exact period.
#[cfg(not(feature = "note-sequencer"))]
const COUNTER_HZ: u32 = CLOCKS.timer;
#[cfg(feature = "note-sequencer")]
const COUNTER_HZ: u32 = 1_000_000;

fn configure() {
    #[cfg(feature = "wiring-meb1")]
    pac::RCC.apb1enr().modify(|w| w.set_tim14en(true));
    #[cfg(not(feature = "wiring-meb1"))]
    pac::RCC.apb2enr().modify(|w| w.set_tim8en(true));

    #[cfg(not(feature = "note-sequencer"))]
    {
        TIMER.cr1().write(|_| {});
        TIMER.dier().write(|_| {});
    }
    TIMER.psc().write_value(CLOCKS.prescaler(COUNTER_HZ));

    #[cfg(not(feature = "note-sequencer"))]
    {
        load(fixed::PERIOD, false);
        pwm::channel!(TIMER, CHANNEL, write);
        TIMER.bdtr().write(|w| w.set_moe(true));
    }
    #[cfg(feature = "note-sequencer")]
    {
        pwm::channel!(TIMER, CHANNEL, modify);
        #[cfg(not(feature = "wiring-meb1"))]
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
