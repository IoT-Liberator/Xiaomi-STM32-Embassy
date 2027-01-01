//! One release per accepted key or chord. The next press in ../panel.rs
//! confirms a restart or filter reset before the five-second deadline.
use super::{Chord, Controls, Effect, Effects, Role};
use crate::keys::{BACK_CANCEL_MS, CODE_MS, FILTER_MS, POWER_MS, RESTART_MS, SHORT_MS, SOUND_MS};
use crate::{ConfirmAction, Note, Overlay, Status};

impl<P: crate::PanelProfile> Controls<P> {
    pub(super) fn release(
        &mut self,
        mask: u8,
        elapsed: u64,
        now: u64,
        st: &Status,
        ui: &mut super::Feedback<'_>,
        out: &mut Effects,
    ) {
        let role = self.map().role(mask);
        if self.fault && mask == self.map().restart {
            if elapsed >= RESTART_MS {
                self.arm(ConfirmAction::RestartFan, now, ui);
                return;
            }
            if role == Some(Role::TouchModeHoldPower) && elapsed >= SHORT_MS {
                ui.show(Overlay::Note(Note::Cancelled), now);
            }
            // The serial panel still needs this key for a local power cycle.
            if role != Some(Role::StartOrAdvance) {
                return;
            }
        }
        if let Some(action) = self.threshold(mask, elapsed, st) {
            if let Some(effect) = self.allowed(action, st) {
                out.push(effect);
            }
        } else if mask == self.map().pair {
            self.release_chord(elapsed, now, st, ui, out);
        } else if let Some(role) = self.map().tap(mask, elapsed) {
            let action = match role {
                Role::TouchModeHoldPower => return self.touch_release(elapsed, now, st, ui, out),
                Role::BrightnessSoundCode => return self.back_release(elapsed, now, st, ui, out),
                Role::Power => Effect::SetPower(!st.powered),
                Role::StartOrAdvance if !st.powered => Effect::SetPower(true),
                Role::StartOrAdvance | Role::ModeAndLock => Effect::NextMode,
                Role::Plasma => Effect::Plasma,
                Role::BrightnessAndPair | Role::Brightness => Effect::NextBrightness,
            };
            if let Some(effect) = self.allowed(action, st) {
                out.push(effect);
            }
        }
    }

    fn release_chord(
        &self,
        elapsed: u64,
        now: u64,
        st: &Status,
        ui: &mut super::Feedback<'_>,
        out: &mut Effects,
    ) {
        let network = self.map().chord == Chord::NetworkResetOnRelease;
        let unlock = st.child_lock;
        let blocked = network && (st.door_open || st.fault.is_some());
        if elapsed >= self.map().pair_ms && !blocked {
            if st.matter {
                if let Some(effect) = self.allowed(Effect::Pairing { unlock }, st) {
                    out.push(effect);
                }
                return;
            }
            if network && st.original {
                out.push(Effect::NetworkReset { unlock });
                return;
            }
            if network && unlock {
                out.push(Effect::Unlock);
                return;
            }
        }
        if network {
            ui.show(Overlay::Note(Note::Cancelled), now);
        }
    }

    fn touch_release(
        &self,
        elapsed: u64,
        now: u64,
        st: &Status,
        ui: &mut super::Feedback<'_>,
        out: &mut Effects,
    ) {
        if elapsed < SHORT_MS {
            if self.wake_only {
                return;
            }
            if matches!(ui.overlay(now), Some(Overlay::Note(_))) {
                ui.clear();
            } else if ui.qr_shown(now) {
                ui.toggle_qr_page();
            } else if !st.door_open
                && let Some(effect) = self.allowed(Effect::NextMode, st)
            {
                out.push(effect);
            }
        } else if !st.door_open && !st.child_lock {
            if elapsed >= POWER_MS {
                out.push(Effect::SetPower(!st.powered));
            } else {
                ui.show(Overlay::Note(Note::Cancelled), now);
            }
        }
    }

    fn back_release(
        &mut self,
        elapsed: u64,
        now: u64,
        st: &Status,
        ui: &mut super::Feedback<'_>,
        out: &mut Effects,
    ) {
        if self.fault {
            return;
        }
        if st.child_lock {
            if elapsed < SHORT_MS {
                ui.show(Overlay::Note(Note::ChildLock), now);
            }
        } else if st.door_open {
            if elapsed >= FILTER_MS {
                self.arm(ConfirmAction::ResetFilter, now, ui);
            } else if elapsed >= SHORT_MS {
                ui.show(Overlay::Note(Note::Cancelled), now);
            }
        } else if elapsed < SHORT_MS || (!st.matter && elapsed >= CODE_MS) {
            out.push(Effect::NextBrightness);
        } else if !(SOUND_MS..BACK_CANCEL_MS).contains(&elapsed) {
            ui.show(Overlay::Note(Note::Cancelled), now);
        } else if elapsed < CODE_MS {
            out.push(Effect::SetSound(!st.sound));
        } else {
            out.push(Effect::MatterCode);
        }
    }
}
