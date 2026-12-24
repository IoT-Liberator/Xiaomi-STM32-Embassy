use crate::{SerialGestures, product::Model};
use purifier_core::{Controller, Mode, Request, Settings, panel};
use purifier_profiles::wire::Product;

/// Feedback for a product input. The controller already received the action.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Effect {
    /// Power changed.
    SetPower(bool),
    /// Show the controller's current mode.
    NextMode,
    /// Show the controller's current brightness.
    NextBrightness,
    /// Local settings were locked.
    LockedTouch,
    /// Lock state changed.
    ChildLock(bool),
    /// Ask the companion for a commissioning window, or an original one to forget its network.
    Pairing,
    /// Show the latest filter estimate.
    FilterLife,
    /// Return to the live reading.
    Main,
    /// Simulated plasma request. Does not drive an output.
    Plasma,
}

/// What a key does once it has been held long enough.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HeldKey {
    /// Child lock on or off.
    Lock(bool),
    /// Open a commissioning window.
    Pairing,
}

/// A key on its way to a hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Hold {
    /// What it will do.
    pub action: HeldKey,
    /// Time held so far.
    pub elapsed_ms: u32,
    /// Time it takes.
    pub total_ms: u32,
}

/// A press this long is no tap: its ring appears.
const RING_MS: u64 = 1000;

#[derive(Clone, Copy)]
enum State {
    // Includes keys held at power-up and overlapping, ambiguous key presses.
    WaitForRelease,
    Idle,
    Down { mask: u8, at: u64 },
}

/// A normalized board key mask and an independent serial gesture decoder.
/// Multiple simultaneous keys never turn into independent taps.
pub struct Controls {
    model: Model,
    state: State,
    /// Since when a key that was down cannot be read.
    unread: Option<u64>,
    serial: SerialGestures,
    plasma_toggle: bool,
}

impl Controls {
    /// Select input roles for the same product as the display and link.
    pub fn new(product: &'static Product) -> Self {
        Self {
            model: Model::for_product(product),
            state: State::WaitForRelease,
            unread: None,
            serial: SerialGestures::default(),
            plasma_toggle: false,
        }
    }

    /// Take the pending change to the simulated plasma setting exactly once.
    pub fn take_plasma_toggle(&mut self) -> bool {
        core::mem::take(&mut self.plasma_toggle)
    }

    /// The keys could not be read. A key that was down is dropped without an
    /// action once this lasts longer than any tap: whether it was held is not
    /// known then.
    pub fn unknown(&mut self, now_ms: u64) {
        let since = *self.unread.get_or_insert(now_ms);
        if matches!(self.state, State::Down { .. }) && now_ms.saturating_sub(since) >= 500 {
            self.state = State::WaitForRelease;
        }
    }

    /// Sample a logical, active-high mask. For Elite this is the low nibble
    /// read over I2C. The other boards supply the GPIOs in button ID order.
    /// Input must first reach the all-released state after boot.
    pub fn sample(&mut self, now_ms: u64, mask: u8, ctl: &mut Controller) -> Option<Effect> {
        self.unread = None;
        let mask = mask
            & match self.model {
                Model::Elite => 15,
                Model::Fourth => 7,
                Model::Smartmi => 3,
            };
        if mask == 0 {
            let State::Down { mask, at } = core::mem::replace(&mut self.state, State::Idle) else {
                return None;
            };
            let elapsed = now_ms.saturating_sub(at);
            return if let Some(hold) = self.hold(mask, elapsed) {
                self.dispatch(hold, ctl)
            } else {
                let action = self.tap(mask, elapsed, ctl)?;
                self.dispatch(action, ctl)
            };
        }
        match self.state {
            State::WaitForRelease => {}
            State::Idle if mask.is_power_of_two() => self.state = State::Down { mask, at: now_ms },
            State::Down { mask: key, at } if mask == key => {
                if let Some(action) = self.hold(key, now_ms.saturating_sub(at)) {
                    self.state = State::WaitForRelease;
                    return self.dispatch(action, ctl);
                }
            }
            _ => self.state = State::WaitForRelease,
        }
        None
    }

    /// The hold under way, from one second on. None for a key without one, and for one the child
    /// lock blocks.
    #[must_use]
    pub fn held(&self, now_ms: u64, settings: Settings) -> Option<Hold> {
        let State::Down { mask, at } = self.state else {
            return None;
        };
        let elapsed = now_ms.saturating_sub(at);
        let action = match (self.model, mask) {
            (Model::Elite | Model::Fourth, 2) => HeldKey::Lock(!settings.child_lock),
            (Model::Elite, 8) | (Model::Fourth, 4) if !settings.child_lock => HeldKey::Pairing,
            _ => return None,
        };
        (elapsed >= RING_MS).then_some(Hold {
            action,
            elapsed_ms: u32::try_from(elapsed).unwrap_or(u32::MAX),
            total_ms: 7000,
        })
    }

    fn tap(&self, key: u8, elapsed: u64, ctl: &Controller) -> Option<Action> {
        let on = ctl.settings().power;
        match self.model {
            Model::Elite if !(21..500).contains(&elapsed) => None,
            Model::Fourth if elapsed < 30 => None,
            Model::Smartmi if elapsed < 50 => None,
            Model::Smartmi => match key {
                1 if !on => Some(Action::Power(true)),
                1 => Some(Action::Advance),
                2 if elapsed < 5000 => Some(Action::Brightness),
                _ => None,
            },
            Model::Elite | Model::Fourth => match key {
                1 => Some(Action::Power(!on)),
                2 => Some(Action::Advance),
                4 if self.model == Model::Elite => Some(Action::Plasma),
                4 | 8 => Some(Action::Brightness),
                _ => None,
            },
        }
    }

    fn hold(&self, key: u8, elapsed: u64) -> Option<Action> {
        match (self.model, key, elapsed) {
            (Model::Smartmi, 1, 2000..) => Some(Action::Power(false)),
            (Model::Elite, 2, 7001..) | (Model::Fourth, 2, 7000..) => Some(Action::Lock),
            // Use the companion's negotiated pairing flow for the rear key.
            (Model::Elite, 8, 7001..) | (Model::Fourth, 4, 7000..) => Some(Action::Pairing),
            _ => None,
        }
    }

    /// Submit one validated serial ID, or None to interrupt a sequence.
    /// Disabled input also clears the pending count. No GPIO event is synthesized.
    pub fn gesture(
        &mut self,
        enabled: bool,
        id: Option<u8>,
        ctl: &mut Controller,
    ) -> Option<Effect> {
        if self.model != Model::Smartmi {
            return None;
        }
        let active = enabled && ctl.settings().power;
        let action = match self.serial.qualify(active, id)? {
            1 => Action::Main,
            2 => Action::FilterLife,
            3 => Action::Advance,
            4 => Action::Reverse,
            5 => Action::Power(false),
            _ => return None,
        };
        self.dispatch(action, ctl)
    }

    fn dispatch(&mut self, action: Action, ctl: &mut Controller) -> Option<Effect> {
        let settings = ctl.settings();
        if settings.child_lock && !matches!(action, Action::Lock) {
            return Some(Effect::LockedTouch);
        }
        match action {
            Action::Power(on) => {
                ctl.apply(Request::SetPower(on)).ok()?;
                Some(Effect::SetPower(on))
            }
            Action::Lock => {
                ctl.apply(Request::SetChildLock(!settings.child_lock))
                    .ok()?;
                Some(Effect::ChildLock(!settings.child_lock))
            }
            Action::Pairing => Some(Effect::Pairing),
            _ if !settings.power => None,
            Action::Advance => {
                for request in panel::next_mode_for(ctl).requests() {
                    ctl.apply(request).ok()?;
                }
                Some(Effect::NextMode)
            }
            Action::Reverse => {
                // The three-mode serial panel cycles in the opposite direction.
                let mode = match settings.mode {
                    Mode::Auto => Mode::Favorite,
                    Mode::Favorite => Mode::Sleep,
                    Mode::Sleep => Mode::Auto,
                    Mode::Manual => return None,
                };
                ctl.apply(Request::SetMode(mode)).ok()?;
                Some(Effect::NextMode)
            }
            Action::Brightness => {
                for request in panel::next_brightness(settings).requests() {
                    ctl.apply(request).ok()?;
                }
                Some(Effect::NextBrightness)
            }
            Action::Plasma => {
                self.plasma_toggle = !self.plasma_toggle;
                Some(Effect::Plasma)
            }
            Action::Main => Some(Effect::Main),
            Action::FilterLife => Some(Effect::FilterLife),
        }
    }
}

enum Action {
    Power(bool),
    Advance,
    Reverse,
    Lock,
    Pairing,
    Brightness,
    Plasma,
    Main,
    FilterLife,
}
