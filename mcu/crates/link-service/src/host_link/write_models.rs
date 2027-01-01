//! Common property writes. Model-specific extensions are resolved separately.
use miio_device::profile::{Field, ModelProperty, Profile};
use miio_device::{PropertyWrite, WrittenValue, code};
use purifier_core::{Controller, Mode, Request};

use super::HostLink;
use super::write_property::apply_code;
use crate::mode_from_code;

pub(super) fn mapped_code(ctl: &mut Controller, profile: &Profile, prop: PropertyWrite) -> i32 {
    use Field::{Brightness, Buzzer, ChildLock, Favorite, Mode, Power, Preset};
    let Some(field) = profile.field((prop.siid, prop.piid)) else {
        return code::UNKNOWN;
    };
    let request = match (field, prop.value) {
        (Power, WrittenValue::Bool(on)) => Some(Request::SetPower(on)),
        (Mode, WrittenValue::Int(n)) => mode_from_code(n).map(Request::SetMode),
        (Preset, WrittenValue::Int(n)) => u8::try_from(n).ok().map(Request::SetFanLevel),
        (Favorite, WrittenValue::Int(n)) => u8::try_from(n).ok().map(Request::SetFavoriteLevel),
        (Brightness, WrittenValue::Int(n)) => u8::try_from(n)
            .ok()
            .filter(|&n| n <= profile.controls.brightness_max)
            .map(|n| Request::SetBrightness(profile.brightness(n))),
        (Buzzer, WrittenValue::Bool(on)) => Some(Request::SetBuzzer(on)),
        (ChildLock, WrittenValue::Bool(on)) => Some(Request::SetChildLock(on)),
        (Power | Mode | Preset | Favorite | Brightness | Buzzer | ChildLock, _) => None,
        _ => return code::NOT_WRITABLE,
    };
    request.map_or(code::BAD_VALUE, |r| apply_code(ctl, r, code::BAD_VALUE))
}

/// Writes of 4 and 4 Pro to the favorite speed and the manual level.
pub(super) fn speed_code(ctl: &mut Controller, extra: ModelProperty, value: WrittenValue) -> i32 {
    let WrittenValue::Int(n) = value else {
        return code::BAD_VALUE;
    };
    let request = match extra {
        ModelProperty::FavoriteRpm => u16::try_from(n).ok().map(Request::SetFavoriteRpm),
        ModelProperty::FavoriteLevel => u8::try_from(n).ok().map(Request::SetFavoriteLevel),
        _ => u8::try_from(n).ok().map(Request::SetFanLevel),
    };
    let result = request.map_or(code::BAD_VALUE, |r| apply_code(ctl, r, code::BAD_VALUE));
    if result == code::OK && matches!(extra, ModelProperty::SpeedBand | ModelProperty::ManualLevel)
    {
        return apply_code(ctl, Request::SetMode(Mode::Manual), code::FAILED);
    }
    result
}

impl HostLink {
    /// The host or the key of the Elite switches the plasma stage.
    pub fn switch_plasma(&mut self, on: bool, mode: Mode) {
        self.model_state.plasma.switch(on, mode == Mode::Sleep);
    }
}
