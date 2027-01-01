//! Fixed-pitch speaker wiring. The tone timer owns the tone duration.
use super::{COUNTER_HZ, pwm, sequence};
use crate::board::wiring::{BUZZER_AF, BuzzerPin, BuzzerTimer};
use embassy_stm32::Peri;

pub(super) const PERIOD: u32 = COUNTER_HZ / purifier_profiles::tone::KEY_CHIRP_HZ as u32;
const _: () = assert!(PERIOD >= 2 && PERIOD <= 0x1_0000);

/// Buzzer output owning the timer and pin.
pub struct Buzzer {
    _timer: Peri<'static, BuzzerTimer>,
    _pin: Peri<'static, BuzzerPin>,
}

impl Buzzer {
    /// Configure the silent timer before routing the tone to the pad.
    pub fn new(timer: Peri<'static, BuzzerTimer>, mut pin: Peri<'static, BuzzerPin>) -> Self {
        let (gpio, index) = crate::drivers::io::pin(&mut pin);
        sequence::init();
        pwm::connect(gpio, [index], BUZZER_AF);
        Self {
            _timer: timer,
            _pin: pin,
        }
    }

    /// Play through the timer while retaining ownership of the timer and its pin.
    pub fn play(&mut self, notes: &'static [purifier_profiles::tone::Note]) {
        sequence::play(notes);
    }
}
