//! The state of the two keys and what a press starts. The display task feeds [`Panel::dispatch`]
//! with key edges and the time.

use crate::{Effect, Effects, Key};
use purifier_ui::{ConfirmAction, Note, Overlay, Status, Ui};

mod held;
mod release;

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
}
