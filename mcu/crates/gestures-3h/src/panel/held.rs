//! What happens while keys are held: the ring fills, a limit passes, a confirmation runs out.
//! The firmware calls [`Panel::tick`] for it.

use super::{Gesture, Panel, elapsed};
use crate::{
    BACK_CANCEL_MS, CODE_MS, COMBO_FACTORY_MS, COMBO_PAIR_MS, CONFIRM_MS, Effect, Effects,
    FILTER_MS, Key, POWER_MS, RESTART_MS, SHORT_MS, SOUND_MS,
};
use purifier_ui::ring::{STEPS, steps_for};
use purifier_ui::{HoldAction, Note, Overlay, Status, Ui};

fn ring(e: u64, total: u64) -> u16 {
    steps_for(
        u32::try_from(e).unwrap_or(u32::MAX),
        u32::try_from(total).unwrap_or(u32::MAX),
    )
}

fn secs_until(now: u64, until: u64) -> u8 {
    u8::try_from(until.saturating_sub(now).div_ceil(1000)).unwrap_or(u8::MAX)
}

impl Panel {
    /// Advance timers: rings, thresholds that fire while held, the confirmation window.
    pub fn tick(&mut self, now: u64, st: &Status, ui: &mut Ui) -> Effects {
        let mut out = Effects::default();
        if let Some((action, until)) = self.confirm {
            if now >= until {
                self.confirm = None;
                self.unshow(ui);
                self.note(ui, Note::Cancelled, now);
            } else {
                self.show(
                    ui,
                    Overlay::Confirm {
                        action,
                        steps: ring(until.saturating_sub(now), CONFIRM_MS),
                    },
                    now,
                );
            }
            return out;
        }
        match self.gesture {
            Gesture::Single {
                key,
                since,
                wake_only,
                done: false,
            } => {
                let e = elapsed(now, since);
                if e >= SHORT_MS {
                    let done = match key {
                        Key::Touch => self.touch_held(e, now, st, ui),
                        Key::Back => self.back_held(e, now, st, ui),
                    };
                    self.gesture = Gesture::Single {
                        key,
                        since,
                        wake_only,
                        done,
                    };
                }
            }
            Gesture::Combo {
                since,
                beeped,
                done: false,
            } => {
                let e = elapsed(now, since);
                let beep = e >= COMBO_PAIR_MS && !beeped;
                if beep {
                    out.push(Effect::Beep);
                }
                let done = e >= COMBO_FACTORY_MS;
                if done {
                    out.push(Effect::FactoryReset);
                    self.note(ui, Note::Resetting, now);
                } else if !st.matter && !st.original && !st.child_lock {
                    let o = Overlay::Hold {
                        action: HoldAction::FactoryReset,
                        steps: ring(e, COMBO_FACTORY_MS),
                        countdown: Some(secs_until(now, since.saturating_add(COMBO_FACTORY_MS))),
                    };
                    self.show(ui, o, now);
                } else if e >= COMBO_PAIR_MS {
                    let o = Overlay::Hold {
                        action: HoldAction::FactoryReset,
                        steps: ring(e - COMBO_PAIR_MS, COMBO_FACTORY_MS - COMBO_PAIR_MS),
                        countdown: Some(secs_until(now, since.saturating_add(COMBO_FACTORY_MS))),
                    };
                    self.show(ui, o, now);
                } else {
                    let action = if st.matter {
                        HoldAction::Pairing {
                            unlock: st.child_lock,
                        }
                    } else if st.original {
                        HoldAction::NetworkReset {
                            unlock: st.child_lock,
                        }
                    } else {
                        HoldAction::Lock(false)
                    };
                    let o = Overlay::Hold {
                        action,
                        steps: ring(e, COMBO_PAIR_MS),
                        countdown: None,
                    };
                    self.show(ui, o, now);
                }
                self.gesture = Gesture::Combo {
                    since,
                    beeped: beeped || beep,
                    done,
                };
            }
            _ => {}
        }
        out
    }

    /// Touch held alone past [`SHORT_MS`]; returns whether the gesture is spent.
    fn touch_held(&mut self, e: u64, now: u64, st: &Status, ui: &mut Ui) -> bool {
        if st.fault.is_some() && !st.door_open {
            let o = Overlay::Hold {
                action: HoldAction::RestartFan,
                steps: ring(e, RESTART_MS),
                countdown: None,
            };
            self.show(ui, o, now);
            return false;
        }
        if st.door_open {
            return true;
        }
        if st.child_lock {
            self.note(ui, Note::ChildLock, now);
            return true;
        }
        let action = if st.powered {
            HoldAction::PowerOff
        } else {
            HoldAction::PowerOn
        };
        let o = Overlay::Hold {
            action,
            steps: ring(e, POWER_MS),
            countdown: None,
        };
        self.show(ui, o, now);
        false
    }

    /// Back held alone past [`SHORT_MS`]; returns whether the gesture is spent.
    fn back_held(&mut self, e: u64, now: u64, st: &Status, ui: &mut Ui) -> bool {
        if st.fault.is_some() && !st.door_open {
            return true;
        }
        if st.child_lock {
            self.note(ui, Note::ChildLock, now);
            return true;
        }
        if st.door_open {
            let o = Overlay::Hold {
                action: HoldAction::ResetFilter,
                steps: ring(e, FILTER_MS),
                countdown: None,
            };
            self.show(ui, o, now);
            return false;
        }
        if st.matter && e >= BACK_CANCEL_MS {
            self.unshow(ui);
            self.note(ui, Note::Cancelled, now);
            return true;
        }
        if st.matter && e >= CODE_MS {
            let o = Overlay::Hold {
                action: HoldAction::MatterCode,
                // Armed: full ring until the release, or until the cancel at 10 s.
                steps: STEPS,
                countdown: None,
            };
            self.show(ui, o, now);
        } else if e >= CODE_MS {
            // MIIO: no step after sound; the release changes brightness, as v17.
            self.unshow(ui);
        } else {
            let o = Overlay::Hold {
                action: HoldAction::Sound(!st.sound),
                steps: ring(e, SOUND_MS),
                countdown: None,
            };
            self.show(ui, o, now);
        }
        false
    }
}
