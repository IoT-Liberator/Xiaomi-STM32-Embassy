//! What the host asks for is done here: each property of a pending `set_properties` and a pending
//! action go to the code for their service or model, and the results back to the device. The link
//! calls it after every read of the UART.

use miio_device::profile::{Extra, Field, Properties};
use miio_device::{BATCH, Pending, Scalar, SetProp, code};
use purifier_core::{Controller, Request};

use super::Front;
use super::actions::action_code;
use super::write_models::{mapped_code, speed_code};

/// Result of switching on with an open contact. Positive, unlike every error.
const OPEN: i32 = 1;

impl Front {
    pub(super) fn settle(&mut self, ctl: &mut Controller) {
        if let Some((siid, aiid)) = self.miio.action() {
            let profile = self.miio.profile();
            let result = if matches!(profile.actions, [.., Some(reset)] if reset == (siid, aiid)) {
                self.product.write(Extra::UsedHours, Scalar::Int(0))
            } else {
                action_code(profile, ctl, (siid, aiid))
            };
            self.miio.settle_action(result);
            return;
        }
        if !matches!(self.miio.pending(), Pending::Set) {
            return;
        }
        let mut codes = [code::UNKNOWN; BATCH];
        let mut index = 0usize;
        while index < self.miio.set_len() {
            let Some(slot) = codes.get_mut(index) else {
                break;
            };
            if let Some(prop) = self.miio.set_prop(index) {
                *slot = self.code_for(ctl, index, prop);
            }
            index = index.saturating_add(1);
        }
        self.miio.settle_set(&codes);
    }

    /// One property of a `set_properties`, with the v17 checks and result codes (the SET
    /// table at RAM `0x20014704`).
    fn code_for(&mut self, ctl: &mut Controller, index: usize, prop: SetProp) -> i32 {
        let siid = prop.siid;
        if siid == miio_device::EXT_SIID {
            return self.service91_code(ctl, index, prop);
        }
        let profile = self.miio.profile();
        if let Properties::Mapped(..) = profile.properties {
            if self.product.power_refused
                && profile.field((siid, prop.piid)) == Some(Field::Power)
                && prop.value == Scalar::Bool(true)
            {
                return OPEN;
            }
            if let Some(Field::Product(extra)) = profile.field((siid, prop.piid)) {
                return match extra {
                    Extra::FavoriteRpm
                    | Extra::FavoriteLevel
                    | Extra::SpeedBand
                    | Extra::ManualLevel => speed_code(ctl, extra, prop.value),
                    Extra::Plasma => {
                        let Scalar::Bool(on) = prop.value else {
                            return code::BAD_VALUE;
                        };
                        self.switch_plasma(on, ctl.settings().mode);
                        code::OK
                    }
                    _ => self.product.write(extra, prop.value),
                };
            }
            return mapped_code(ctl, profile, prop);
        }
        self.mb3_code(ctl, index, prop)
    }
}

pub(super) fn apply_code(ctl: &mut Controller, request: Request, refused: i32) -> i32 {
    if ctl.apply(request).is_ok() {
        code::OK
    } else {
        refused
    }
}
