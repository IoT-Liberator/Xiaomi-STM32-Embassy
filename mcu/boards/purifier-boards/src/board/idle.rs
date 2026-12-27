//! Pin assignments for peripherals that start later, and fixed levels.
//! Retain ownership for the application's lifetime. Configuring an alternate
//! function does not start the corresponding timer, UART or any PWM channels.
use embassy_stm32::{
    Peri,
    gpio::{AfType, Flex, Level, OutputType, Pin, Speed},
};
#[cfg(feature = "meb1")]
use embassy_stm32::{
    peripherals::*,
    timer::{Ch1, Ch2, Ch3, TimerPin},
    usart::{RxPin, TxPin},
};
#[cfg(any(feature = "mb5", feature = "vb4"))]
use embassy_stm32::{
    peripherals::*,
    usart::{Instance, RxPin, TxPin},
};

/// `af` takes a function number without a check, and `rx` none. This does not compile if the
/// part has no such route from pin to peripheral.
#[cfg(feature = "meb1")]
fn _routes()
where
    PA11: TxPin<USART6>,
    PA12: RxPin<USART6>,
    PA7: TimerPin<TIM14, Ch1>,
    PA9: TimerPin<TIM1, Ch2>,
    PA15: TimerPin<TIM2, Ch1>,
    PB10: TimerPin<TIM2, Ch3>,
    PC7: TimerPin<TIM8, Ch2>,
    PC8: TimerPin<TIM8, Ch3>,
{
}
#[cfg(any(feature = "mb5", feature = "vb4"))]
fn _routes() {
    fn uart<T: Instance, A, Tx: TxPin<T, A>, Rx: RxPin<T, A>>() {}
    #[cfg(feature = "mb5")]
    uart::<USART2, _, PA2, PA3>();
    #[cfg(feature = "vb4")]
    uart::<UART5, _, PC12, PD2>();
}

#[cfg(feature = "meb1")]
pub(crate) type Reserved = [Flex<'static>; 15];
#[cfg(feature = "mb5")]
pub(crate) type Reserved = [Flex<'static>; 10];
#[cfg(feature = "vb4")]
pub(crate) type Reserved = [Flex<'static>; 10];
#[cfg(feature = "za1")]
pub(crate) type Reserved = [Flex<'static>; 7];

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

// Emergency stops also run before init can hand out any GPIO handles.
// Bind each register address to the same pin type consumed at startup.
#[cfg(not(feature = "za1"))]
macro_rules! active_high {
    ($pin:ident, $port:ident, $bit:literal) => {
        pub(crate) struct $pin;
        impl $pin {
            pub(super) fn claim(
                self,
                pin: Peri<'static, embassy_stm32::peripherals::$pin>,
            ) -> Flex<'static> {
                latch(pin, Level::Low)
            }
            pub(crate) fn set(self, high: bool) {
                let bit = if high { $bit } else { $bit + 16 };
                embassy_stm32::pac::$port
                    .bsrr()
                    .write_value(embassy_stm32::pac::gpio::regs::Bsrr(1 << bit));
            }
        }
    };
}

#[cfg(feature = "meb1")]
active_high!(PA1, GPIOA, 1);
#[cfg(feature = "meb1")]
active_high!(PB3, GPIOB, 3);
#[cfg(feature = "meb1")]
active_high!(PC11, GPIOC, 11);
#[cfg(any(feature = "mb5", feature = "vb4"))]
active_high!(PC13, GPIOC, 13);
