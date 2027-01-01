//! Every input reaches this state machine on the control task. Press duration
//! comes from acquisition timestamps, even when several transitions are queued.
//! A confirmation is armed on release and consumed by the next press, never
//! by a display tick or a radio request.

use super::{
    CONFIRM_MS, Effect, Effects, Key,
    layout::{Chord, ELITE_TAP_END_MS, KeyMap, KeyTone, Role},
};
use crate::{ConfirmAction, Note, Overlay, Status, Ui, panel::SerialGestures};
use purifier_core::panel::{Event, Press};
use purifier_profiles::wire::Product;

/// A gesture may consult or update a display when one exists. Headless
/// controls have no asleep screen, visible note or QR page to dismiss.
struct Feedback<'a>(Option<&'a mut Ui>);

impl Feedback<'_> {
    fn input(&mut self, now: u64) {
        if let Some(ui) = self.0.as_deref_mut() {
            ui.input(now);
        }
    }

    fn show(&mut self, overlay: Overlay, now: u64) {
        if let Some(ui) = self.0.as_deref_mut() {
            ui.show(overlay, now);
        }
    }

    fn overlay(&self, now: u64) -> Option<Overlay> {
        self.0.as_deref().and_then(|ui| ui.overlay(now))
    }

    fn asleep(&self, now: u64, status: &Status) -> bool {
        self.0.as_deref().is_some_and(|ui| ui.asleep(now, status))
    }

    fn qr_shown(&self, now: u64) -> bool {
        self.0.as_deref().is_some_and(|ui| ui.qr_shown(now))
    }

    fn toggle_qr_page(&mut self) {
        if let Some(ui) = self.0.as_deref_mut() {
            ui.toggle_qr_page();
        }
    }

    fn clear(&mut self) {
        if let Some(ui) = self.0.as_deref_mut() {
            ui.clear();
        }
    }
}

mod held;
mod release;

/// A logical input at the time supplied to [`Controls::sample`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    /// Complete active-high sample. None means that the bus read failed.
    Mask(Option<u8>),
    /// A qualified change on one independently debounced input.
    Edge(Key, bool),
    /// Advance the timers when an edge source has nothing new.
    Tick,
    /// Validated serial gesture ID, or None to clear the repeat counter.
    Gesture(Option<u8>),
}

/// State of the current press, its feedback and any confirming tap.
pub struct Controls<P = &'static Product> {
    profile: P,
    mask: u8,
    press: Press,
    unread: Option<u64>,
    fault: bool,
    serial: SerialGestures,
    wake_only: bool,
    beeped: bool,
    confirm: Option<(ConfirmAction, u64)>,
}

impl<P: crate::PanelProfile> Controls<P> {
    /// Select key roles from the same product as the controller and link.
    pub fn new(profile: P) -> Self {
        Self {
            profile,
            mask: 0,
            press: Press::Cancelled,
            unread: None,
            fault: false,
            serial: SerialGestures::default(),
            wake_only: false,
            beeped: false,
            confirm: None,
        }
    }

    fn map(&self) -> &'static KeyMap {
        KeyMap::for_controls(self.profile.product().panel.controls)
    }

    /// True while a gesture or a confirmation needs time updates.
    #[must_use]
    pub const fn busy(&self) -> bool {
        matches!(self.press, Press::Held { .. }) || self.confirm.is_some()
    }

    /// Process one timestamped input and return its effects in order. The
    /// caller applies them before presenting the next input.
    pub fn sample(&mut self, now: u64, input: Input, st: &Status, ui: &mut Ui) -> Effects {
        self.sample_with_display(now, input, st, Some(ui))
    }

    pub(crate) fn sample_with_display(
        &mut self,
        now: u64,
        input: Input,
        st: &Status,
        ui: Option<&mut Ui>,
    ) -> Effects {
        let mut ui = Feedback(ui);
        let out = self.resolve(now, input, st, &mut ui);
        let Some(ui) = ui.0 else {
            return out;
        };
        for effect in out.iter() {
            use crate::screens::BrightnessView;
            let overlay = match effect {
                Effect::NextMode => Overlay::Mode(ui.profile().next_mode(st.mode)),
                Effect::NextBrightness => Overlay::Brightness(match st.brightness {
                    BrightnessView::Bright => BrightnessView::Dim,
                    BrightnessView::Dim => BrightnessView::Off,
                    BrightnessView::Off => BrightnessView::Bright,
                }),
                Effect::SetSound(on) => Overlay::Note(Note::Sound { on }),
                Effect::LockedTouch => Overlay::Note(Note::ChildLock),
                _ => continue,
            };
            ui.show(overlay, now);
        }
        out
    }

    fn resolve(&mut self, now: u64, input: Input, st: &Status, ui: &mut Feedback<'_>) -> Effects {
        let mut out = Effects::default();
        let fault = st.fault.is_some() && !st.door_open;
        if self.fault != fault || st.update.is_some() {
            self.fault = fault;
            self.confirm = None;
            self.press = Press::Cancelled;
            Self::clear_hold(ui, now);
        }
        let mask = match input {
            Input::Gesture(id) => {
                if self.map().serial_gestures {
                    let enabled = st.update.is_none() && st.powered;
                    if let Some(id) = self.serial.qualify(enabled, id) {
                        let action = match id {
                            1 => Effect::Main,
                            2 => Effect::FilterLife,
                            3 => Effect::NextMode,
                            4 => Effect::PreviousMode,
                            5 => Effect::SetPower(false),
                            _ => return out,
                        };
                        ui.input(now);
                        if let Some(effect) = self.allowed(action, st) {
                            out.push(effect);
                        }
                    }
                }
                return out;
            }
            Input::Mask(None) => {
                // A long gap cannot prove that a tap became a hold.
                let since = *self.unread.get_or_insert(now);
                if now.saturating_sub(since) >= ELITE_TAP_END_MS {
                    self.press = Press::Cancelled;
                    self.confirm = None;
                    Self::clear_hold(ui, now);
                }
                return out;
            }
            Input::Mask(Some(mask)) => self.map().wired(mask),
            Input::Edge(key, down) => {
                let bit = 1 << key.id();
                if (self.mask & bit != 0) == down {
                    return out;
                }
                // The physical debouncer has already observed an up level.
                if self.mask == 0 && down {
                    self.press = Press::Released;
                }
                self.mask ^ bit
            }
            Input::Tick => self.mask,
        };
        self.unread = None;
        self.mask = mask;
        if st.update.is_some() {
            return out;
        }
        self.advance_confirmation(now, ui);
        match self.press.sample(Some(self.map().pair), mask, now) {
            Some(Event::Start) => self.press_key(now, st, ui, &mut out),
            Some(Event::Held(elapsed)) => self.held(elapsed, now, st, ui, &mut out),
            Some(Event::Released { mask, elapsed }) => {
                Self::clear_hold(ui, now);
                self.release(mask, elapsed, now, st, ui, &mut out);
            }
            None if self.confirm.is_none() => Self::clear_hold(ui, now),
            None => {}
        }
        if !out.is_empty() && self.map().tone != KeyTone::Press {
            ui.input(now);
            if self.map().tone == KeyTone::Action {
                out.push(Effect::Chirp);
            }
        }
        out
    }

    /// A disabled serial receiver cannot retain part of a gesture.
    pub(crate) fn clear_gestures(&mut self) {
        self.serial = SerialGestures::default();
    }

    fn clear_hold(ui: &mut Feedback<'_>, now: u64) {
        if matches!(
            ui.overlay(now),
            Some(Overlay::Hold { .. } | Overlay::Confirm { .. })
        ) {
            ui.clear();
        }
    }

    fn arm(&mut self, action: ConfirmAction, now: u64, ui: &mut Feedback<'_>) {
        self.confirm = Some((action, now.saturating_add(CONFIRM_MS)));
        self.advance_confirmation(now, ui);
    }

    fn press_key(&mut self, now: u64, st: &Status, ui: &mut Feedback<'_>, out: &mut Effects) {
        let role = self.map().role(self.mask);
        let chord = self.mask == self.map().pair;
        self.beeped = false;
        self.wake_only = role == Some(Role::TouchModeHoldPower) && ui.asleep(now, st);
        if self.map().tone == KeyTone::Press {
            ui.input(now);
            out.push(Effect::Chirp);
        }
        if let Some((action, _)) = self.confirm.take() {
            Self::clear_hold(ui, now);
            self.press = Press::Cancelled;
            if self.mask != self.map().restart {
                ui.show(Overlay::Note(Note::Cancelled), now);
            } else {
                match action {
                    ConfirmAction::RestartFan if self.fault => out.push(Effect::RestartFan),
                    // The account supplies the result after the gesture is applied.
                    ConfirmAction::ResetFilter => out.push(Effect::ResetFilter),
                    _ => ui.show(Overlay::Note(Note::Cancelled), now),
                }
            }
        } else if chord {
            self.held(0, now, st, ui, out);
        }
    }

    fn allowed(&self, effect: Effect, st: &Status) -> Option<Effect> {
        let unlocked = match effect {
            Effect::ChildLock(_) => true,
            Effect::Pairing { .. } | Effect::FactoryReset => self.map().pair_when_locked,
            _ => false,
        };
        if st.child_lock && !unlocked {
            return Some(Effect::LockedTouch);
        }
        let standby = matches!(
            effect,
            Effect::SetPower(_)
                | Effect::ChildLock(_)
                | Effect::Pairing { .. }
                | Effect::PairingKey
                | Effect::FactoryReset
        );
        (st.powered || standby).then_some(effect)
    }
}
