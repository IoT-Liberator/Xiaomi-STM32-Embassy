//! The fan interlock controls each fitted ionizer, plasma and UV output.
//! The board map supplies the same active-high outputs used during initialization.
use crate::board::wiring;

pub(crate) fn set(ionizer_or_plasma: bool, uv: bool) {
    #[cfg(wired = "ionizer")]
    wiring::IONIZER.set(ionizer_or_plasma);
    #[cfg(wired = "plasma")]
    wiring::PLASMA.set(ionizer_or_plasma);
    #[cfg(wired = "uv")]
    wiring::UV.set(uv);
    #[cfg(not(any(wired = "ionizer", wired = "plasma")))]
    let _ = ionizer_or_plasma;
    #[cfg(not(wired = "uv"))]
    let _ = uv;
}

/// Single register writes, without locks, including from the fault handler.
pub(crate) fn off() {
    set(false, false);
}
