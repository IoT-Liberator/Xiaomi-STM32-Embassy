//! Writes of the Elite, 4, 4 Pro and Smartmi: from the meaning their table gives an address to a
//! request to the controller.

use miio_device::profile::{Extra, Field, Profile};
use miio_device::{Scalar, SetProp, code};
use purifier_core::{Controller, Mode, Request};

use super::Front;
use super::write_property::apply_code;
use crate::mode_from_code;

pub(super) fn mapped_code(ctl: &mut Controller, profile: &Profile, prop: SetProp) -> i32 {
    use Field::{Brightness, Buzzer, ChildLock, Favorite, Mode, Power, Preset};
    let Some(field) = profile.field((prop.siid, prop.piid)) else {
        return code::UNKNOWN;
    };
    let request = match (field, prop.value) {
        (Power, Scalar::Bool(on)) => Some(Request::SetPower(on)),
        (Mode, Scalar::Int(n)) => mode_from_code(n).map(Request::SetMode),
        (Preset, Scalar::Int(n)) => u8::try_from(n).ok().map(Request::SetFanLevel),
        (Favorite, Scalar::Int(n)) => u8::try_from(n).ok().map(Request::SetFavoriteLevel),
        (Brightness, Scalar::Int(n)) => u8::try_from(n)
            .ok()
            .filter(|&n| n <= 2)
            .map(|n| Request::SetBrightness(profile.brightness(n))),
        (Buzzer, Scalar::Bool(on)) => Some(Request::SetBuzzer(on)),
        (ChildLock, Scalar::Bool(on)) => Some(Request::SetChildLock(on)),
        (Power | Mode | Preset | Favorite | Brightness | Buzzer | ChildLock, _) => None,
        _ => return code::NOT_WRITABLE,
    };
    request.map_or(code::BAD_VALUE, |r| apply_code(ctl, r, code::BAD_VALUE))
}

/// Writes of 4 and 4 Pro to the favorite speed and the manual level.
pub(super) fn speed_code(ctl: &mut Controller, extra: Extra, value: Scalar) -> i32 {
    let Scalar::Int(n) = value else {
        return code::BAD_VALUE;
    };
    let request = match extra {
        Extra::FavoriteRpm => u16::try_from(n).ok().map(Request::SetFavoriteRpm),
        Extra::FavoriteLevel => u8::try_from(n).ok().map(Request::SetFavoriteLevel),
        _ => u8::try_from(n).ok().map(Request::SetFanLevel),
    };
    let result = request.map_or(code::BAD_VALUE, |r| apply_code(ctl, r, code::BAD_VALUE));
    if result == code::OK && matches!(extra, Extra::SpeedBand | Extra::ManualLevel) {
        return apply_code(ctl, Request::SetMode(Mode::Manual), code::FAILED);
    }
    result
}

impl Front {
    /// The host or the key of the Elite switches the plasma stage.
    pub fn switch_plasma(&mut self, on: bool, mode: Mode) {
        self.product.plasma.switch(on, mode == Mode::Sleep);
    }
}
