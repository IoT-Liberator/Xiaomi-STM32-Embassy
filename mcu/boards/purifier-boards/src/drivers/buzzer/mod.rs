//! One PWM output per buzzer. The timer measures each note and pause
//! independently of task scheduling. The Elite also strikes a chime
//! with a separate GPIO pulse.
//! The selected pin map supplies the tone route through `board/pinout.rs`.
use super::pwm;
use crate::{
    board::wiring::{BUZZER_CHANNEL as CHANNEL, BUZZER_TIMER as TIMER, BuzzerPin, BuzzerTimer},
    clocks::CLOCKS,
};
use embassy_stm32::{Peri, rcc};
use purifier_profiles::boards::Buzzer as Circuit;

mod sequence;
pub(crate) use sequence::silence;

// The fixed gate uses the full timer clock. Sequenced pitches use whole microseconds.
const COUNTER_HZ: u32 = match crate::board::ACTIVE_TARGET.product().board.buzzer {
    Circuit::Gate => CLOCKS.timer,
    Circuit::Sequenced | Circuit::Chime => 1_000_000,
};
const PERIOD: u32 = COUNTER_HZ / purifier_profiles::tone::KEY_CHIRP_HZ as u32;
const _: () = assert!(PERIOD >= 2 && PERIOD <= 0x1_0000);

/// Buzzer output owning the timer and pin.
pub struct Buzzer {
    _timer: Peri<'static, BuzzerTimer>,
    _pin: embassy_stm32::gpio::Flex<'static>,
}

impl Buzzer {
    /// Configure the silent timer before routing the tone to the pad.
    pub fn new(timer: Peri<'static, BuzzerTimer>, pin: Peri<'static, BuzzerPin>) -> Self {
        sequence::init();
        Self {
            _timer: timer,
            _pin: crate::board::idle::tone(pin),
        }
    }

    /// Play through the timer while retaining ownership of the timer and its pin.
    pub fn play(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        sequence::play(notes);
    }
}

fn configure() {
    // The timer is exclusively ours. Drop any inherited counter, interrupt,
    // input capture and preload state before connecting the output.
    rcc::enable_and_reset::<BuzzerTimer>();
    TIMER.psc().write_value(CLOCKS.prescaler(COUNTER_HZ));
    load(PERIOD, false);
    pwm::channel!(TIMER, CHANNEL);
    #[cfg(tone_timer = "8")]
    TIMER.bdtr().write(|w| w.set_moe(true));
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
