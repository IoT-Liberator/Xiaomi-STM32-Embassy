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
    /// Restore the default settings and have the companion reset itself.
    FactoryReset,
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
    Pairing {
        /// The child lock is on and comes off too.
        unlock: bool,
    },
    /// Default settings, and the companion resets itself.
    FactoryReset {
        /// Seconds until then.
        seconds: u8,
    },
}

/// What is known of the companion. It decides what holding two keys does.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Host {
    /// Not known, or not known yet.
    #[default]
    Unknown,
    /// It knows service 91.
    Extended,
    /// An original one.
    Original,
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
/// Multiple simultaneous keys never turn into independent taps. One pair of them
/// has a hold of its own.
pub struct Controls {
    model: Model,
    state: State,
    /// Since when a key that was down cannot be read.
    unread: Option<u64>,
    serial: SerialGestures,
    plasma_toggle: bool,
    host: Host,
}

/// Holding two keys this long is a factory reset, whatever the companion is.
const FACTORY_MS: u64 = 15_000;

impl Controls {
    /// Select input roles for the same product as the display and link.
    pub fn new(product: &'static Product) -> Self {
        Self {
            model: Model::for_product(product),
            state: State::WaitForRelease,
            unread: None,
            serial: SerialGestures::default(),
            plasma_toggle: false,
            host: Host::Unknown,
        }
    }

    /// Say what the companion is, before each sample.
    pub fn set_host(&mut self, host: Host) {
        self.host = host;
    }

    /// The two keys that belong together, and how long the original firmware wants
    /// them held.
    const fn pair(&self) -> (u8, u64) {
        match self.model {
            Model::Elite => (0b110, 9900),
            Model::Fourth => (0b011, 6600),
            Model::Smartmi => (0b011, 6100),
        }
    }

    /// Take the pending change to the plasma setting exactly once.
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
            } else if mask == self.pair().0 {
                let action = self.let_go(elapsed)?;
                self.dispatch(action, ctl)
            } else {
                let action = self.tap(mask, elapsed, ctl)?;
                self.dispatch(action, ctl)
            };
        }
        let pair = self.pair().0;
        match self.state {
            State::WaitForRelease => {}
            State::Idle if mask.is_power_of_two() || mask == pair => {
                self.state = State::Down { mask, at: now_ms };
            }
            State::Down { mask: key, at } if mask == key => {
                if let Some(action) = self.hold(key, now_ms.saturating_sub(at)) {
                    self.state = State::WaitForRelease;
                    return self.dispatch(action, ctl);
                }
            }
            // The second key of the pair: its time starts now.
            State::Down { mask: key, .. } if mask == pair && key & pair == key => {
                self.state = State::Down { mask, at: now_ms };
            }
            // The first of the two goes up.
            State::Down { mask: key, at } if key == pair && mask & pair == mask => {
                self.state = State::WaitForRelease;
                let action = self.let_go(now_ms.saturating_sub(at))?;
                return self.dispatch(action, ctl);
            }
            _ => self.state = State::WaitForRelease,
        }
        None
    }

    /// The pair is released early. That is the way to a commissioning window.
    fn let_go(&self, elapsed: u64) -> Option<Action> {
        (self.host == Host::Extended && elapsed >= self.pair().1).then_some(Action::UnlockAndPair)
    }

    /// The hold under way, from one second on. None for a key without one, and for one the child
    /// lock blocks.
    #[must_use]
    pub fn held(&self, now_ms: u64, settings: Settings) -> Option<Hold> {
        let State::Down { mask, at } = self.state else {
            return None;
        };
        let elapsed = now_ms.saturating_sub(at);
        let (pair, short) = self.pair();
        if mask == pair {
            if elapsed < RING_MS || self.model == Model::Elite && settings.child_lock {
                return None;
            }
            let (from, to) = match self.host {
                Host::Extended if elapsed < short => (0, short),
                Host::Extended => (short, FACTORY_MS),
                Host::Original => (0, short),
                Host::Unknown => (0, FACTORY_MS),
            };
            let left = to.saturating_sub(elapsed).div_ceil(1000);
            let action = if self.host == Host::Extended && elapsed < short {
                HeldKey::Pairing {
                    unlock: settings.child_lock,
                }
            } else {
                HeldKey::FactoryReset {
                    seconds: u8::try_from(left).unwrap_or(u8::MAX),
                }
            };
            return Some(Hold {
                action,
                elapsed_ms: u32::try_from(elapsed.saturating_sub(from)).unwrap_or(u32::MAX),
                total_ms: u32::try_from(to.saturating_sub(from)).unwrap_or(u32::MAX),
            });
        }
        let action = match (self.model, mask) {
            (Model::Elite | Model::Fourth, 2) => HeldKey::Lock(!settings.child_lock),
            (Model::Elite, 8) | (Model::Fourth, 4) if !settings.child_lock => {
                HeldKey::Pairing { unlock: false }
            }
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
        let (pair, short) = self.pair();
        if key == pair {
            let after = if self.host == Host::Original {
                short
            } else {
                FACTORY_MS
            };
            return (elapsed >= after).then_some(Action::FactoryReset);
        }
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
        // Two keys work with the lock on, as in the original firmware of each model.
        let free = match action {
            Action::Lock => true,
            Action::UnlockAndPair | Action::FactoryReset => self.model != Model::Elite,
            _ => false,
        };
        if settings.child_lock && !free {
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
            Action::UnlockAndPair => {
                ctl.apply(Request::SetChildLock(false)).ok()?;
                Some(Effect::Pairing)
            }
            Action::FactoryReset => Some(Effect::FactoryReset),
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
    UnlockAndPair,
    FactoryReset,
    Brightness,
    Plasma,
    Main,
    FilterLife,
}
