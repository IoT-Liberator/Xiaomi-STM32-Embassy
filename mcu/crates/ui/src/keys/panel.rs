//! The state of the two keys and what a press starts. The display task feeds [`Panel::dispatch`]
//! with key edges and the time.
//! Releasing a long press arms a confirmation in `panel/release.rs`.
//! `press` consumes it on the next key edge. Only Touch can confirm it.
//! `panel/held.rs` also expires the prompt when no further edge arrives.

use crate::keys::{
    Effect, Effects, Key,
    layout::KeyMap,
    tracker::{Event, Press},
};
use crate::{ConfirmAction, Note, Overlay, Status, Ui};

mod held;
mod release;

/// Gesture state of the front panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel {
    mask: u8,
    gesture: Press,
    wake_only: bool,
    beeped: bool,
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
        edges: impl IntoIterator<Item = crate::Edge<Key>>,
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
            mask: 0,
            gesture: Press::Idle,
            wake_only: false,
            beeped: false,
            confirm: None,
            showing: false,
        }
    }

    /// Whether a gesture or a confirmation runs: tick at least every 100 ms then.
    #[must_use]
    pub const fn busy(&self) -> bool {
        !matches!(self.gesture, Press::Idle) || self.confirm.is_some()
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
        let bit = 1 << key.id();
        if (self.mask & bit != 0) == down {
            return out;
        }
        self.mask ^= bit;
        let event = self.gesture.sample(
            KeyMap::for_model(purifier_profiles::Model::Mb3),
            self.mask,
            now,
        );
        if st.update.is_some() {
            if self.mask != 0 {
                self.gesture = Press::WaitForRelease;
            }
            self.confirm = None;
            self.unshow(ui);
        } else if down {
            self.press(key, now, st, ui, &mut out);
        } else if let Some(Event::Released { mask, elapsed }) = event {
            self.release(mask, elapsed, now, st, ui, &mut out);
        }
        out
    }

    fn arm_confirmation(&mut self, action: ConfirmAction, now: u64, st: &Status, ui: &mut Ui) {
        self.confirm = Some((action, now.saturating_add(crate::keys::CONFIRM_MS)));
        self.tick(now, st, ui);
    }

    // An edge can arrive before the next timer tick. Check its timestamp here too.
    fn press(&mut self, key: Key, now: u64, st: &Status, ui: &mut Ui, out: &mut Effects) {
        let asleep = ui.asleep(now, st);
        ui.input(now);
        out.push(Effect::Chirp);
        if let Some((action, _)) = self.confirm.take().filter(|(_, until)| now < *until) {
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
            self.gesture = Press::WaitForRelease;
            return;
        }
        self.wake_only = asleep && key == Key::Touch;
        self.beeped = false;
        self.tick(now, st, ui);
    }
}
