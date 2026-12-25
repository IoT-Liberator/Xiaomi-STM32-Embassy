//! The ionizer of 4 and 4 Pro on PC13, the plasma stage and the UV lamp of the
//! Elite on PC11 and PB3. High is on. The set-up owns the pins and leaves them
//! low. Everything that stops the fan in an emergency calls [`off`].
use embassy_stm32::pac::{GPIOC, gpio::regs::Bsrr};

#[cfg(feature = "meb1")]
const IONIZER: u32 = 11;
#[cfg(not(feature = "meb1"))]
const IONIZER: u32 = 13;
#[cfg(feature = "meb1")]
const UV: u32 = 3;

/// The half word that sets a pin, or the one that resets it.
const fn level(pin: u32, high: bool) -> Bsrr {
    Bsrr(1 << if high { pin } else { pin + 16 })
}

pub(super) fn set(ionizer: bool, uv: bool) {
    // The Smartmi has neither, and nothing known on the pin.
    #[cfg(not(feature = "meb1"))]
    if super::identify::kind() == super::Kind::Za1 {
        return;
    }
    GPIOC.bsrr().write_value(level(IONIZER, ionizer));
    #[cfg(feature = "meb1")]
    embassy_stm32::pac::GPIOB.bsrr().write_value(level(UV, uv));
    #[cfg(not(feature = "meb1"))]
    let _ = uv;
}

/// Without waiting for locks: single writes that no other context can tear.
pub(super) fn off() {
    set(false, false);
}
