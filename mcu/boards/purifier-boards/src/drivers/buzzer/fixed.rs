//! Fixed-pitch speaker wiring. The tone timer owns the tone duration.
use super::{COUNTER_HZ, sequence};
use crate::board::wiring::{BuzzerPin, BuzzerTimer};
use embassy_stm32::Peri;

pub(super) const PERIOD: u32 = COUNTER_HZ / purifier_profiles::tone::KEY_CHIRP_HZ as u32;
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
