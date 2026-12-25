//! The ionizer of 4 and 4 Pro on PC13, the plasma stage and the UV lamp of the
//! Elite on PC11 and PB3. High is on. The set-up owns the pins and leaves them
//! low. Everything that stops the fan in an emergency calls [`off`].
use embassy_stm32::pac::{GPIOC, gpio::regs::Bsrr};

/// The ionizer's or the plasma stage's pin.
fn ionizer_pin() -> Option<u32> {
    match super::identify::kind() {
        super::Kind::Mb5 | super::Kind::Mb5a | super::Kind::Vb4 => Some(13),
        super::Kind::Meb1 => Some(11),
        // Neither, and nothing known on the pin.
        super::Kind::Za1 | super::Kind::Mb3 => None,
    }
}
#[cfg(feature = "f412")]
const UV: u32 = 3;

/// The half word that sets a pin, or the one that resets it.
const fn level(pin: u32, high: bool) -> Bsrr {
    Bsrr(1 << if high { pin } else { pin + 16 })
}

pub(super) fn set(ionizer: bool, uv: bool) {
    if let Some(pin) = ionizer_pin() {
        GPIOC.bsrr().write_value(level(pin, ionizer));
    }
    #[cfg(feature = "f412")]
    if super::identify::kind() == super::Kind::Meb1 {
        embassy_stm32::pac::GPIOB.bsrr().write_value(level(UV, uv));
    }
    #[cfg(not(feature = "f412"))]
    let _ = uv;
}

/// Without waiting for locks: single writes that no other context can tear.
pub(super) fn off() {
    set(false, false);
}
