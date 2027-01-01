//! What the host asks for is done here: each property of a pending `set_properties` and a pending
//! action go to the code for their service or model, and the results back to the device. The link
//! calls it after every read of the UART.

use miio_device::profile::{Dialect, Field, ModelProperty};
use miio_device::{BATCH_MAX, PendingRequest, PropertyWrite, WrittenValue, code};
use purifier_core::{Controller, Request};

use super::HostLink;
use super::actions::action_code;
use super::write_models::{mapped_code, speed_code};

/// Result of switching on with an open contact. Positive, unlike every error.
const OPEN: i32 = 1;

impl HostLink {
    pub(super) fn settle(&mut self, ctl: &mut Controller) {
        if let Some((siid, aiid)) = self.miio.action() {
            let profile = self.miio.profile();
            let result = if matches!(profile.actions, [.., Some(reset)] if reset == (siid, aiid)) {
                self.model_state
                    .write(ModelProperty::UsedHours, WrittenValue::Int(0))
            } else {
                action_code(profile, ctl, (siid, aiid))
            };
            self.miio.answer_action(result);
            return;
        }
        if !matches!(self.miio.pending(), PendingRequest::Set) {
            return;
        }
        let mut codes = [code::UNKNOWN; BATCH_MAX];
        let mut index = 0usize;
        while index < self.miio.pending_set_len() {
            let Some(slot) = codes.get_mut(index) else {
                break;
            };
            if let Some(prop) = self.miio.pending_write(index) {
                *slot = self.code_for(ctl, index, prop);
            }
            index = index.saturating_add(1);
        }
        self.miio.answer_set(&codes);
    }

    /// Interpret one property using the product dialect and shared service 91.
    fn code_for(&mut self, ctl: &mut Controller, index: usize, prop: PropertyWrite) -> i32 {
        let siid = prop.siid;
        if siid == miio_device::EXTENSION_SERVICE {
            return self.write_service91_property(ctl, index, prop);
        }
        let profile = self.miio.profile();
        if self.model_state.power_refused
            && profile.field((siid, prop.piid)) == Some(Field::Power)
            && prop.value == WrittenValue::Bool(true)
        {
            return OPEN;
        }
        if profile.dialect == Dialect::Mapped {
            let field = profile.field((siid, prop.piid));
            if let Some(Field::ModelSpecific(extra)) = field {
                return match extra {
                    ModelProperty::FavoriteRpm
                        if !matches!(
                            (profile.controls.favorite_rpm, prop.value),
                            (Some((min, max)), WrittenValue::Int(rpm))
                                if (i32::from(min)..=i32::from(max)).contains(&rpm)
                        ) =>
                    {
                        code::BAD_VALUE
                    }
                    ModelProperty::FavoriteRpm | ModelProperty::FavoriteLevel => {
                        let code = speed_code(ctl, extra, prop.value);
                        if code == code::OK {
                            self.model_state.favorite_unset = false;
                            self.model_state.favorite_rpm = ctl.favorite_rpm();
                        }
                        code
                    }
                    ModelProperty::SpeedBand | ModelProperty::ManualLevel => {
                        speed_code(ctl, extra, prop.value)
                    }
                    ModelProperty::Plasma => {
                        let WrittenValue::Bool(on) = prop.value else {
                            return code::BAD_VALUE;
                        };
                        self.switch_plasma(on, ctl.settings().mode);
                        code::OK
                    }
                    _ => self.model_state.write(extra, prop.value),
                };
            }
            let result = mapped_code(ctl, profile, prop);
            if result == code::OK && field == Some(Field::Favorite) {
                self.model_state.favorite_unset = false;
            }
            return result;
        }
        self.write_v17_property(ctl, index, prop)
    }
}

pub(super) fn apply_code(ctl: &mut Controller, request: Request, refused: i32) -> i32 {
    if ctl.apply(request).is_ok() {
        code::OK
    } else {
        refused
    }
}
