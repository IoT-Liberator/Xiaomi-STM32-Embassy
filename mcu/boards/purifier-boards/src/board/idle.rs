//! Pin assignments for peripherals that start later, and fixed levels.
//! Retain ownership for the application's lifetime. Configuring an alternate
//! function does not start the corresponding timer, UART or any PWM channels.
#[cfg(wired = "floating_diagnostic")]
use embassy_stm32::usart::{Instance, RxPin, TxPin};
#[cfg(wired = "high_speed_diagnostic")]
use embassy_stm32::usart::{Instance, RxPin, TxPin};
use embassy_stm32::{
    Peri,
    gpio::{AfType, Flex, OutputType, Pin, Speed},
};

#[cfg(wired = "floating_diagnostic")]
pub(super) fn low_tx_floating_rx<T: Instance, A>(
    tx: Peri<'static, impl TxPin<T, A>>,
    rx: Peri<'static, impl RxPin<T, A>>,
) -> (Flex<'static>, Flex<'static>) {
    (af(tx), self::rx(rx))
}

#[cfg(wired = "high_speed_diagnostic")]
pub(super) fn very_high_af8<T: Instance>(
    tx: Peri<'static, impl TxPin<T>>,
    rx: Peri<'static, impl RxPin<T>>,
) -> (Flex<'static>, Flex<'static>) {
    (af(tx, 8), af(rx, 8))
}

#[cfg(wired = "pulled_high")]
pub(super) fn latch_pulled_high(mut pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let (port, n) = crate::drivers::io::pin(&mut pin);
    let held = latch(pin, Level::High);
    port.pupdr()
        .modify(|w| w.set_pupdr(n, embassy_stm32::pac::gpio::vals::Pupdr::PULL_UP));
    held
}

#[cfg(wired = "latched_pads")]
use embassy_stm32::gpio::Level;

#[cfg(wired = "latched_pads")]
pub(super) fn latch(pin: Peri<'static, impl Pin>, level: Level) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_level(level);
    pin.set_as_output(Speed::Low);
    pin
}

#[cfg(wired = "floating_diagnostic")]
pub(super) fn rx(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_as_input(embassy_stm32::gpio::Pull::None);
    pin
}

/// Bind the speaker output using the selected GPIO controller. A fixed
/// gate takes this step only after the timer is running with zero duty.
pub(crate) fn tone(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    #[cfg(stm32f4)]
    return af(pin, super::wiring::BUZZER_AF);
    #[cfg(not(stm32f4))]
    af(pin)
}

#[cfg(not(stm32f4))]
fn af(pin: Peri<'static, impl Pin>) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    pin.set_as_af_unchecked(AfType::output(OutputType::PushPull, Speed::Low));
    pin
}

#[cfg(stm32f4)]
fn af(pin: Peri<'static, impl Pin>, number: u8) -> Flex<'static> {
    let speed = if number == 8 {
        Speed::VeryHigh
    } else {
        Speed::Low
    };
    let mut pin = Flex::new(pin);
    pin.set_as_af_unchecked(number, AfType::output(OutputType::PushPull, speed));
    pin
}

// A fault can precede HAL initialization. The output's identity is a
// compile-time constant. Only the normal startup path can claim the pin.
#[cfg(any(wired = "strike", wired = "plasma", wired = "uv", wired = "ionizer"))]
pub(crate) struct ActiveHigh(pub(crate) (u8, u8));

#[cfg(any(wired = "strike", wired = "plasma", wired = "uv", wired = "ionizer"))]
impl ActiveHigh {
    pub(crate) fn set(self, high: bool) {
        use embassy_stm32::pac;
        let (port, pin) = self.0;
        let block = match port {
            0 => pac::GPIOA,
            1 => pac::GPIOB,
            2 => pac::GPIOC,
            3 => pac::GPIOD,
            _ => unreachable!("unsupported treatment GPIO port"),
        };
        let bit = if high { pin } else { pin + 16 };
        block.bsrr().write_value(pac::gpio::regs::Bsrr(1 << bit));
    }
}
