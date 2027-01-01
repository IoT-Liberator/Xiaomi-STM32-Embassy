//! Pin assignments for peripherals that start later, and fixed levels.
//! Retain ownership for the application's lifetime. Configuring an alternate
//! function does not start the corresponding timer, UART or any PWM channels.
#[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
use embassy_stm32::usart::{Instance, RxPin, TxPin};
use embassy_stm32::{
    Peri,
    gpio::{AfType, Flex, Level, OutputType, Pin, Speed},
};
#[cfg(feature = "wiring-meb1")]
use embassy_stm32::{
    peripherals::*,
    timer::{Ch1, Ch2, Ch3, TimerPin},
    usart::{Instance, RxPin, TxPin},
};

/// Type-check the timer pads that are reserved before the timer starts.
#[cfg(feature = "wiring-meb1")]
fn _routes()
where
    PA7: TimerPin<TIM14, Ch1>,
    PA9: TimerPin<TIM1, Ch2>,
    PA15: TimerPin<TIM2, Ch1>,
    PB10: TimerPin<TIM2, Ch3>,
    PC7: TimerPin<TIM8, Ch2>,
    PC8: TimerPin<TIM8, Ch3>,
{
}
#[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
pub(super) fn low_tx_floating_rx<T: Instance, A>(
    tx: Peri<'static, impl TxPin<T, A>>,
    rx: Peri<'static, impl RxPin<T, A>>,
) -> (Flex<'static>, Flex<'static>) {
    (af(tx), self::rx(rx))
}

#[cfg(feature = "wiring-meb1")]
pub(super) fn very_high_af8<T: Instance>(
    tx: Peri<'static, impl TxPin<T>>,
    rx: Peri<'static, impl RxPin<T>>,
) -> (Flex<'static>, Flex<'static>) {
    (af(tx, 8), af(rx, 8))
}

#[cfg(feature = "wiring-meb1")]
pub(super) fn latch_pulled_high(mut pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let (port, n) = crate::drivers::io::pin(&mut pin);
    let held = latch(pin, Level::High);
    port.pupdr()
        .modify(|w| w.set_pupdr(n, embassy_stm32::pac::gpio::vals::Pupdr::PULL_UP));
    held
}

pub(super) fn latch(pin: Peri<'static, impl Pin>, level: Level) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_level(level);
    pin.set_as_output(Speed::Low);
    pin
}

#[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
pub(super) fn rx(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_as_input(embassy_stm32::gpio::Pull::None);
    pin
}

#[cfg(not(feature = "wiring-meb1"))]
pub(super) fn af(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_as_af_unchecked(AfType::output(OutputType::PushPull, Speed::Low));
    pin
}

#[cfg(feature = "wiring-meb1")]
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
#[cfg(not(feature = "wiring-za1"))]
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

#[cfg(feature = "wiring-meb1")]
active_high!(PA1, GPIOA, 1);
#[cfg(feature = "wiring-meb1")]
active_high!(PB3, GPIOB, 3);
#[cfg(feature = "wiring-meb1")]
active_high!(PC11, GPIOC, 11);
#[cfg(any(feature = "wiring-mb5", feature = "wiring-ac-m15-sc-b01"))]
active_high!(PC13, GPIOC, 13);
