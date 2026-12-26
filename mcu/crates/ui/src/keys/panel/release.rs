//! What letting go of a key does, by how long it was held. Called by [`Panel::key`].
//! RestartFan and ResetFilter arm a prompt here. See `Panel::press` in
//! `../panel.rs` for the separate Touch edge that emits the effect.

use super::Panel;
use crate::keys::{
    CODE_MS, COMBO_PAIR_MS, Effect, Effects, FILTER_MS, POWER_MS, RESTART_MS, SHORT_MS, SOUND_MS,
};
use crate::screens::BrightnessView;
use crate::{ConfirmAction, Note, Overlay, Status, Ui};

const fn next_brightness(b: BrightnessView) -> BrightnessView {
    match b {
        BrightnessView::Bright => BrightnessView::Dim,
        BrightnessView::Dim => BrightnessView::Off,
        BrightnessView::Off => BrightnessView::Bright,
    }
}

impl Panel {
    pub(super) fn release(
        &mut self,
        mask: u8,
        e: u64,
        now: u64,
        st: &Status,
        ui: &mut Ui,
        out: &mut Effects,
    ) {
        match mask {
            1 => self.touch_release(e, self.wake_only, now, st, ui, out),
            2 => self.back_release(e, now, st, ui, out),
            3 => {
                self.unshow(ui);
                if e < COMBO_PAIR_MS || st.fault.is_some() || st.door_open {
                    self.note(ui, Note::Cancelled, now);
                } else if st.matter {
                    out.push(Effect::Pairing {
                        unlock: st.child_lock,
                    });
                } else if st.original {
                    out.push(Effect::NetworkReset {
                        unlock: st.child_lock,
                    });
                } else if st.child_lock {
                    out.push(Effect::Unlock);
                } else {
                    // Nothing goes to an ESP32 that is not known yet.
                    self.note(ui, Note::Cancelled, now);
                }
            }
            _ => {}
        }
    }

    fn touch_release(
        &mut self,
        e: u64,
        wake_only: bool,
        now: u64,
        st: &Status,
        ui: &mut Ui,
        out: &mut Effects,
    ) {
        let fault = st.fault.is_some() && !st.door_open;
        if e < SHORT_MS {
            if wake_only {
                return;
            }
            if matches!(ui.overlay(now), Some(Overlay::Note(_))) {
                // A tap closes a notice.
                ui.clear();
            } else if ui.qr_shown(now) {
                ui.toggle_qr_page();
            } else if fault || st.door_open {
            } else if st.child_lock {
                self.note(ui, Note::ChildLock, now);
                out.push(Effect::LockedTouch);
            } else if st.powered {
                out.push(Effect::NextMode);
                let next = ui.profile().next_mode(st.mode);
                self.show(ui, Overlay::Mode(next), now);
            }
            return;
        }
        self.unshow(ui);
        if fault {
            if e >= RESTART_MS {
                self.arm_confirmation(ConfirmAction::RestartFan, now, st, ui);
            } else {
                self.note(ui, Note::Cancelled, now);
            }
        } else if st.door_open || st.child_lock {
        } else if e >= POWER_MS {
            out.push(Effect::SetPower(!st.powered));
        } else {
            self.note(ui, Note::Cancelled, now);
        }
    }

    fn back_release(&mut self, e: u64, now: u64, st: &Status, ui: &mut Ui, out: &mut Effects) {
        if st.fault.is_some() && !st.door_open {
            return;
        }
        if st.child_lock {
            if e < SHORT_MS {
                self.note(ui, Note::ChildLock, now);
            }
            return;
        }
        if st.door_open {
            self.unshow(ui);
            if e >= FILTER_MS {
                self.arm_confirmation(ConfirmAction::ResetFilter, now, st, ui);
            } else if e >= SHORT_MS {
                self.note(ui, Note::Cancelled, now);
            }
            return;
        }
        self.unshow(ui);
        if e < SHORT_MS || (!st.matter && e >= CODE_MS) {
            // Short press, or a long one past the sound step on MIIO: brightness, as v17.
            out.push(Effect::NextBrightness);
            self.show(ui, Overlay::Brightness(next_brightness(st.brightness)), now);
        } else if e < SOUND_MS {
            self.note(ui, Note::Cancelled, now);
        } else if e < CODE_MS {
            out.push(Effect::SetSound(!st.sound));
            self.note(ui, Note::Sound { on: !st.sound }, now);
        } else {
            out.push(Effect::MatterCode);
        }
    }
}
