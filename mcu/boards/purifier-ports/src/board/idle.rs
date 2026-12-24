//! Pin assignments for unstarted peripherals and simulated GPIO latches.
//! Retain ownership for the application's lifetime. Configuring an alternate
//! function does not start the corresponding timer, UART or any PWM channels.
use embassy_stm32::{
    Peri,
    gpio::{AfType, Flex, Level, OutputType, Pin, Speed},
};

#[cfg(feature = "meb1")]
pub(super) type Reserved = [Flex<'static>; 16];
#[cfg(feature = "mb5")]
pub(super) type Reserved = [Flex<'static>; 10];
#[cfg(feature = "vb4")]
pub(super) type Reserved = [Flex<'static>; 10];
#[cfg(feature = "za1")]
pub(super) type Reserved = [Flex<'static>; 8];

pub(super) fn latch(pin: Peri<'static, impl Pin>, level: Level) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_level(level);
    pin.set_as_output(Speed::Low);
    pin
}

#[cfg(any(feature = "mb5", feature = "vb4"))]
pub(super) fn rx(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_as_input(embassy_stm32::gpio::Pull::None);
    pin
}

#[cfg(not(feature = "meb1"))]
pub(super) fn af(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_as_af_unchecked(AfType::output(OutputType::PushPull, Speed::Low));
    pin
}

#[cfg(feature = "meb1")]
pub(super) fn af(pin: Peri<'static, impl Pin>, number: u8) -> Flex<'static> {
    let speed = if number == 8 {
        Speed::VeryHigh
    } else {
        Speed::Low
    };
    let mut pin = Flex::new(pin);
    pin.set_as_af_unchecked(number, AfType::output(OutputType::PushPull, speed));
    pin
}
