//! Hold thresholds, countdowns and the confirmation window. A release
//! between two samples checks the same thresholds in release.rs.
use super::{Chord, Controls, Effect, Effects, Press, Role};
use crate::keys::{
    BACK_CANCEL_MS, CODE_MS, COMBO_FACTORY_MS, CONFIRM_MS, FILTER_MS, POWER_MS, RESTART_MS,
    SHORT_MS, SOUND_MS,
    layout::{HOLD_RING_MS, LongPress},
};
use crate::ring::steps_for;
use crate::{HoldAction, Note, Overlay, Status};

fn ring(elapsed: u64, total: u64) -> u16 {
    steps_for(
        u32::try_from(elapsed).unwrap_or(u32::MAX),
        u32::try_from(total).unwrap_or(u32::MAX),
    )
}

fn show(ui: &mut super::Feedback<'_>, now: u64, action: HoldAction, elapsed: u64, total: u64) {
    let countdown = (action == HoldAction::FactoryReset)
        .then(|| u8::try_from(total.saturating_sub(elapsed).div_ceil(1000)).unwrap_or(u8::MAX));
    ui.show(
        Overlay::Hold {
            action,
            steps: ring(elapsed, total),
            countdown,
        },
        now,
    );
}

impl<P: crate::PanelProfile> Controls<P> {
    pub(super) fn advance_confirmation(&mut self, now: u64, ui: &mut super::Feedback<'_>) {
        if let Some((action, until)) = self.confirm {
            if now >= until {
                self.confirm = None;
                Self::clear_hold(ui, now);
                ui.show(Overlay::Note(Note::Cancelled), now);
            } else {
                ui.show(
                    Overlay::Confirm {
                        action,
                        steps: ring(until - now, CONFIRM_MS),
                    },
                    now,
                );
            }
        }
    }

    /// The threshold is inclusive, whether the keys remain down or have
    /// just been released. Only an original host permits the shorter reset.
    pub(super) fn threshold(&self, mask: u8, elapsed: u64, st: &Status) -> Option<Effect> {
        if mask == self.map().pair {
            return (elapsed >= self.factory_ms(st)).then_some(Effect::FactoryReset);
        }
        let (action, after) = self.map().hold(mask)?;
        (elapsed >= after).then_some(match action {
            LongPress::PowerOff => Effect::SetPower(false),
            LongPress::Lock => Effect::ChildLock(!st.child_lock),
            LongPress::Pairing => Effect::PairingKey,
        })
    }

    fn factory_ms(&self, st: &Status) -> u64 {
        if st.original && self.map().chord == Chord::FactoryResetWhileHeld {
            self.map().pair_ms
        } else {
            COMBO_FACTORY_MS
        }
    }

    pub(super) fn held(
        &mut self,
        elapsed: u64,
        now: u64,
        st: &Status,
        ui: &mut super::Feedback<'_>,
        out: &mut Effects,
    ) {
        let mask = self.mask;
        let pair = mask == self.map().pair;
        let restart = self.fault && mask == self.map().restart;
        if pair
            && self.map().chord == Chord::NetworkResetOnRelease
            && elapsed >= self.map().pair_ms
            && !self.beeped
        {
            out.push(Effect::Beep);
            self.beeped = true;
        }
        if !restart && let Some(action) = self.threshold(mask, elapsed, st) {
            self.press = Press::Cancelled;
            Self::clear_hold(ui, now);
            if let Some(effect) = self.allowed(action, st) {
                if effect == Effect::FactoryReset {
                    ui.show(Overlay::Note(Note::Resetting), now);
                }
                out.push(effect);
            }
            return;
        }
        if pair {
            self.chord_ring(elapsed, now, st, ui);
            return;
        }
        if elapsed < SHORT_MS {
            return;
        }
        if restart {
            show(ui, now, HoldAction::RestartFan, elapsed, RESTART_MS);
            return;
        }
        match self.map().role(mask) {
            Some(Role::TouchModeHoldPower | Role::BrightnessSoundCode) => {
                let touch = self.map().role(mask) == Some(Role::TouchModeHoldPower);
                if self.fault || (touch && st.door_open) {
                    self.press = Press::Cancelled;
                } else if st.child_lock {
                    self.press = Press::Cancelled;
                    ui.show(Overlay::Note(Note::ChildLock), now);
                } else if touch {
                    let action = if st.powered {
                        HoldAction::PowerOff
                    } else {
                        HoldAction::PowerOn
                    };
                    show(ui, now, action, elapsed, POWER_MS);
                } else if st.door_open {
                    show(ui, now, HoldAction::ResetFilter, elapsed, FILTER_MS);
                } else if st.matter && elapsed >= BACK_CANCEL_MS {
                    self.press = Press::Cancelled;
                    ui.show(Overlay::Note(Note::Cancelled), now);
                } else if st.matter && elapsed >= CODE_MS {
                    show(ui, now, HoldAction::MatterCode, CODE_MS, CODE_MS);
                } else if elapsed >= CODE_MS {
                    Self::clear_hold(ui, now);
                } else {
                    show(ui, now, HoldAction::Sound(!st.sound), elapsed, SOUND_MS);
                }
            }
            Some(Role::ModeAndLock | Role::BrightnessAndPair) if !ui.qr_shown(now) => {
                let action = if self.map().role(mask) == Some(Role::ModeAndLock) {
                    HoldAction::Lock(!st.child_lock)
                } else if st.child_lock {
                    return;
                } else if st.original {
                    HoldAction::NetworkReset { unlock: false }
                } else {
                    HoldAction::Pairing { unlock: false }
                };
                ui.input(now);
                show(ui, now, action, elapsed, u64::from(HOLD_RING_MS));
            }
            _ => {}
        }
    }

    fn chord_ring(&self, elapsed: u64, now: u64, st: &Status, ui: &mut super::Feedback<'_>) {
        let network = self.map().chord == Chord::NetworkResetOnRelease;
        if !network {
            if elapsed < SHORT_MS
                || (!self.map().pair_when_locked && st.child_lock)
                || ui.qr_shown(now)
            {
                return;
            }
            ui.input(now);
        }
        let unlock = st.child_lock;
        let short = self.map().pair_ms;
        let first = if st.matter {
            Some(HoldAction::Pairing { unlock })
        } else if network && st.original {
            Some(HoldAction::NetworkReset { unlock })
        } else if network && unlock {
            Some(HoldAction::Lock(false))
        } else {
            None
        };
        if let Some(action) = first
            && elapsed < short
        {
            show(ui, now, action, elapsed, short);
        } else {
            let from = if first.is_some() { short } else { 0 };
            show(
                ui,
                now,
                HoldAction::FactoryReset,
                elapsed - from,
                self.factory_ms(st) - from,
            );
        }
    }
}
