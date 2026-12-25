//! Front-panel input (input specification): the touch key, the back button and the filter door
//! turned into actions, with the feedback drawn before an action applies.
//!
//! Stock gestures keep their stock durations and effects: touch short = next mode, touch held
//! 3 s = power, back short = brightness, both keys 5 s then release = pairing (network reset on
//! MIIO; also unlocks the child lock), both keys 15 s = factory reset. New gestures exist only
//! for new actions: back held 3–6 s = sound, back held 6–10 s = Matter code (with the MIIO extensions), door
//! open + back held 5 s = filter reset, fault screen + touch held 3 s = fan restart. The last two
//! wait for a confirming tap.
//!
//! [`Panel`] keeps the gesture state. The firmware feeds it debounced key edges and a tick (at
//! least every 100 ms while [`Panel::busy`]); it draws its feedback into [`Ui`] and returns
//! [`Effect`]s for the control task to apply. Pure logic over a millisecond clock.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use purifier_ui::ring::{STEPS, steps_for};
use purifier_ui::screens::BrightnessView;
use purifier_ui::{ConfirmAction, HoldAction, Note, Overlay, Status, Ui};

/// A release before this is a short press; the ring appears from here.
pub const SHORT_MS: u64 = 1_000;
/// Touch held: power (stock about 3 s).
pub const POWER_MS: u64 = 3_000;
/// Back held: sound step from here.
pub const SOUND_MS: u64 = 3_000;
/// Back held: Matter code step from here (with the MIIO extensions).
pub const CODE_MS: u64 = 6_000;
/// Back held this long: cancelled.
pub const BACK_CANCEL_MS: u64 = 10_000;
/// Both keys: pairing (network reset on MIIO) from here, with a beep.
pub const COMBO_PAIR_MS: u64 = 5_000;
/// Both keys: factory reset at this point, without waiting for the release.
pub const COMBO_FACTORY_MS: u64 = 15_000;
/// Door open, back held: filter reset.
pub const FILTER_MS: u64 = 5_000;
/// Fault screen, touch held: fan restart.
pub const RESTART_MS: u64 = 3_000;
/// Window for the confirming tap.
pub const CONFIRM_MS: u64 = 5_000;

/// A front-panel key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Capacitive touch key on the front (key 0).
    Touch,
    /// Back push button (key 1).
    Back,
}

impl Key {
    /// Key number on the host link (`Event::Button`) and in the input specification.
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::Touch => 0,
            Self::Back => 1,
        }
    }
}

pub use purifier_ui::Effect;

/// The effects of one call, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Effects {
    items: [Option<Effect>; 4],
}

impl Effects {
    fn push(&mut self, e: Effect) {
        if let Some(slot) = self.items.iter_mut().find(|s| s.is_none()) {
            *slot = Some(e);
        }
    }

    /// The effects in order.
    pub fn iter(&self) -> impl Iterator<Item = Effect> + '_ {
        self.items.iter().flatten().copied()
    }

    /// No effect.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.iter().all(Option::is_none)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gesture {
    Idle,
    /// One key held since `since`. `wake_only`: the screen was dark or dimmed at the press.
    Single {
        key: Key,
        since: u64,
        wake_only: bool,
        done: bool,
    },
    /// Both keys held since `since`.
    Combo {
        since: u64,
        beeped: bool,
        done: bool,
    },
    /// Ignore keys until both are up.
    Spent,
}

/// Gesture state of the front panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    touch: bool,
    back: bool,
    gesture: Gesture,
    confirm: Option<(ConfirmAction, u64)>,
    /// Whether the panel's feedback is the overlay on screen (so clearing it is ours to do).
    showing: bool,
}

impl Default for Panel {
    fn default() -> Self {
        Self::new()
    }
}

fn elapsed(now: u64, since: u64) -> u64 {
    now.saturating_sub(since)
}

fn ring(e: u64, total: u64) -> u16 {
    steps_for(
        u32::try_from(e).unwrap_or(u32::MAX),
        u32::try_from(total).unwrap_or(u32::MAX),
    )
}

fn secs_until(now: u64, until: u64) -> u8 {
    u8::try_from(until.saturating_sub(now).div_ceil(1000)).unwrap_or(u8::MAX)
}

const fn next_brightness(b: BrightnessView) -> BrightnessView {
    match b {
        BrightnessView::Bright => BrightnessView::Dim,
        BrightnessView::Dim => BrightnessView::Off,
        BrightnessView::Off => BrightnessView::Bright,
    }
}

impl Panel {
    /// Deliver each edge at its original timestamp, then advance held gestures
    /// to the current tick. Every effect goes through the same sink.
    pub fn dispatch(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        edges: impl IntoIterator<Item = purifier_ui::Edge<Key>>,
        now: u64,
        mut send: impl FnMut(Effect),
    ) {
        for edge in edges {
            self.key(edge.key, edge.down, edge.at_ms, status, ui)
                .iter()
                .for_each(&mut send);
        }
        self.tick(now, status, ui).iter().for_each(send);
    }

    /// Both keys up, nothing pending.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            touch: false,
            back: false,
            gesture: Gesture::Idle,
            confirm: None,
            showing: false,
        }
    }

    /// Whether a gesture or a confirmation runs: tick at least every 100 ms then.
    #[must_use]
    pub const fn busy(&self) -> bool {
        !matches!(self.gesture, Gesture::Idle) || self.confirm.is_some()
    }

    fn show(&mut self, ui: &mut Ui, o: Overlay, now: u64) {
        ui.show(o, now);
        self.showing = matches!(o, Overlay::Hold { .. } | Overlay::Confirm { .. });
    }

    /// Remove the panel's own ring or confirmation, leaving notes alone.
    fn unshow(&mut self, ui: &mut Ui) {
        if self.showing {
            ui.clear();
            self.showing = false;
        }
    }

    fn note(&mut self, ui: &mut Ui, n: Note, now: u64) {
        self.show(ui, Overlay::Note(n), now);
    }

    /// A debounced key edge at `now`.
    pub fn key(&mut self, key: Key, down: bool, now: u64, st: &Status, ui: &mut Ui) -> Effects {
        let mut out = Effects::default();
        let was = match key {
            Key::Touch => core::mem::replace(&mut self.touch, down),
            Key::Back => core::mem::replace(&mut self.back, down),
        };
        if was == down {
            return out;
        }
        if st.update.is_some() {
            // Update screen: every input is ignored.
            self.gesture = Gesture::Spent;
            self.confirm = None;
            self.unshow(ui);
        } else if down {
            self.press(key, now, st, ui, &mut out);
        } else {
            self.release(key, now, st, ui, &mut out);
        }
        if !self.touch && !self.back && self.gesture == Gesture::Spent {
            self.gesture = Gesture::Idle;
        }
        out
    }

    fn press(&mut self, key: Key, now: u64, st: &Status, ui: &mut Ui, out: &mut Effects) {
        let asleep = ui.asleep(now, st);
        ui.input(now);
        out.push(Effect::Chirp);
        if let Some((action, _)) = self.confirm.take() {
            self.unshow(ui);
            if key == Key::Touch {
                match action {
                    ConfirmAction::ResetFilter => {
                        out.push(Effect::ResetFilter);
                        self.note(ui, Note::FilterLife(100), now);
                    }
                    ConfirmAction::RestartFan => out.push(Effect::RestartFan),
                }
            } else {
                self.note(ui, Note::Cancelled, now);
            }
            self.gesture = Gesture::Spent;
            return;
        }
        self.gesture = match self.gesture {
            // The second key while the first is held and has done nothing yet: the stock
            // combination.
            Gesture::Single { done: false, .. } => Gesture::Combo {
                since: now,
                beeped: false,
                done: false,
            },
            Gesture::Idle => Gesture::Single {
                key,
                since: now,
                wake_only: asleep && key == Key::Touch,
                done: false,
            },
            _ => Gesture::Spent,
        };
        self.tick(now, st, ui);
    }

    fn release(&mut self, key: Key, now: u64, st: &Status, ui: &mut Ui, out: &mut Effects) {
        let gesture = core::mem::replace(&mut self.gesture, Gesture::Spent);
        match gesture {
            Gesture::Single {
                key: held,
                since,
                wake_only,
                done,
            } if held == key => {
                let e = elapsed(now, since);
                if done {
                    return;
                }
                match key {
                    Key::Touch => self.touch_release(e, wake_only, now, st, ui, out),
                    Key::Back => self.back_release(e, now, st, ui, out),
                }
            }
            Gesture::Combo { since, done, .. } if !done => {
                self.unshow(ui);
                let e = elapsed(now, since);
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
                self.confirm = Some((ConfirmAction::RestartFan, now.saturating_add(CONFIRM_MS)));
                self.tick(now, st, ui);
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
                self.confirm = Some((ConfirmAction::ResetFilter, now.saturating_add(CONFIRM_MS)));
                self.tick(now, st, ui);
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
