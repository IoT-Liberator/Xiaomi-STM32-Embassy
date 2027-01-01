//! The fan interlock controls the ionizer on 4 and 4 Pro, plasma and UV on Elite.
//! The board map supplies the same active-high outputs used during initialization.
use crate::board::wiring;

pub(crate) fn set(ionizer_or_plasma: bool, uv: bool) {
    #[cfg(feature = "wiring-meb1")]
    {
        wiring::PLASMA.set(ionizer_or_plasma);
        wiring::UV.set(uv);
    }
    #[cfg(not(feature = "wiring-meb1"))]
    {
        wiring::IONIZER.set(ionizer_or_plasma);
        let _ = uv;
    }
}

/// Single register writes, without locks, including from the fault handler.
pub(crate) fn off() {
    set(false, false);
}
