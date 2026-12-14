//! Local panel actions of the 3H: what a key press asks of the settings.
//!
//! Stock behaviour:
//! - Touch key, short press: cycle the mode Sleep → level 1 → level 2 → level 3 → Favorite →
//!   Auto → Sleep. With the child lock on, nothing changes (the display shows a lock notice).
//! - Touch key, held two seconds: toggle power.
//! - Rear key, short press: cycle the display brightness bright → dim → off → bright.
//!
//! Waking a sleeping display and the two-key combinations (child lock off, Wi-Fi reset) belong to
//! the display and touch slices; this module only maps a single key to settings requests.
use crate::button::Press;
use crate::control::{FAN_LEVEL_MAX, FAN_LEVEL_MIN, Mode, Request, Settings};

/// Touch key hold time for power, in milliseconds.
pub const TOUCH_POWER_HOLD_MS: u32 = 2_000;

/// A front-panel key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Capacitive touch key on the front (key 0).
    Touch,
    /// Rear push button (key 1).
    Rear,
}

/// Settings requests for one key action, applied in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Action {
    /// First request.
    pub first: Option<Request>,
    /// Second request, applied after the first.
    pub second: Option<Request>,
}
impl Action {
    const NONE: Self = Self {
        first: None,
        second: None,
    };
    const fn one(r: Request) -> Self {
        Self {
            first: Some(r),
            second: None,
        }
    }
    const fn two(a: Request, b: Request) -> Self {
        Self {
            first: Some(a),
            second: Some(b),
        }
    }
    /// Requests in order.
    pub fn requests(self) -> impl Iterator<Item = Request> {
        self.first.into_iter().chain(self.second)
    }
}

/// The step of the stock mode cycle the settings are on.
fn next_in_cycle(s: Settings, manual: bool) -> Action {
    match s.mode {
        Mode::Sleep if !manual => Action::one(Request::SetMode(Mode::Favorite)),
        Mode::Sleep => Action::two(
            Request::SetMode(Mode::Manual),
            Request::SetFanLevel(FAN_LEVEL_MIN),
        ),
        Mode::Manual if s.fan_level < FAN_LEVEL_MAX => {
            Action::one(Request::SetFanLevel(s.fan_level.saturating_add(1)))
        }
        Mode::Manual => Action::one(Request::SetMode(Mode::Favorite)),
        Mode::Favorite => Action::one(Request::SetMode(Mode::Auto)),
        Mode::Auto => Action::one(Request::SetMode(Mode::Sleep)),
    }
}

/// Next step of the stock mode cycle (short touch).
#[must_use]
pub fn next_mode(s: Settings) -> Action {
    next_in_cycle(s, true)
}

/// Cycle only through modes supported by the selected product.
#[must_use]
pub fn next_mode_for(ctl: &crate::Controller) -> Action {
    next_in_cycle(ctl.settings(), ctl.has_manual())
}

/// Next brightness, bright → dim → off → bright (short press of the back button).
#[must_use]
pub fn next_brightness(s: Settings) -> Action {
    Action::one(Request::SetBrightness(match s.brightness {
        0 => 2,
        b => b.saturating_sub(1),
    }))
}

/// Settings requests for a qualified key action.
#[must_use]
pub fn action(key: Key, press: Press, s: Settings) -> Action {
    key_action(key, press, s, true)
}

/// Resolve the same physical gesture for the selected product.
#[must_use]
pub fn action_for(key: Key, press: Press, ctl: &crate::Controller) -> Action {
    key_action(key, press, ctl.settings(), ctl.has_manual())
}

fn key_action(key: Key, press: Press, s: Settings, manual: bool) -> Action {
    match (key, press) {
        (Key::Touch, Press::Long) => Action::one(Request::SetPower(!s.power)),
        (Key::Touch, Press::Short) if s.child_lock || !s.power => Action::NONE,
        (Key::Touch, Press::Short) => next_in_cycle(s, manual),
        // Settings brightness: 2 bright, 1 dim, 0 off.
        (Key::Rear, Press::Short) => Action::one(Request::SetBrightness(match s.brightness {
            0 => 2,
            b => b.saturating_sub(1),
        })),
        (Key::Rear, Press::Long) => Action::NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Controller, Settings};

    fn on(mode: Mode, fan_level: u8) -> Settings {
        Settings {
            power: true,
            mode,
            fan_level,
            favorite_level: 0,
            child_lock: false,
            buzzer: true,
            brightness: 2,
        }
    }
    fn press(ctl: &mut Controller, key: Key, p: Press) {
        for r in action(key, p, ctl.settings()).requests() {
            assert!(ctl.apply(r).is_ok());
        }
    }

    #[test]
    fn touch_cycles_the_stock_mode_order() {
        let mut ctl = Controller::new(on(Mode::Sleep, 1), None);
        let mut seen = [(Mode::Sleep, 0u8); 7];
        for slot in &mut seen {
            let s = ctl.settings();
            *slot = (
                s.mode,
                if s.mode == Mode::Manual {
                    s.fan_level
                } else {
                    0
                },
            );
            press(&mut ctl, Key::Touch, Press::Short);
        }
        assert_eq!(
            seen,
            [
                (Mode::Sleep, 0),
                (Mode::Manual, 1),
                (Mode::Manual, 2),
                (Mode::Manual, 3),
                (Mode::Favorite, 0),
                (Mode::Auto, 0),
                (Mode::Sleep, 0),
            ]
        );
    }

    #[test]
    fn child_lock_and_power_off_ignore_a_short_touch() {
        let mut s = on(Mode::Auto, 1);
        s.child_lock = true;
        assert_eq!(action(Key::Touch, Press::Short, s), Action::NONE);
        let mut s = on(Mode::Auto, 1);
        s.power = false;
        assert_eq!(action(Key::Touch, Press::Short, s), Action::NONE);
    }

    #[test]
    fn touch_hold_toggles_power_even_with_the_child_lock() {
        let mut s = on(Mode::Auto, 1);
        s.child_lock = true;
        assert_eq!(
            action(Key::Touch, Press::Long, s).first,
            Some(Request::SetPower(false))
        );
        s.power = false;
        assert_eq!(
            action(Key::Touch, Press::Long, s).first,
            Some(Request::SetPower(true))
        );
    }

    #[test]
    fn rear_cycles_bright_dim_off() {
        let mut ctl = Controller::new(on(Mode::Auto, 1), None);
        let mut seen = [0u8; 4];
        for slot in &mut seen {
            *slot = ctl.settings().brightness;
            press(&mut ctl, Key::Rear, Press::Short);
        }
        assert_eq!(seen, [2, 1, 0, 2]);
        assert_eq!(action(Key::Rear, Press::Long, ctl.settings()), Action::NONE);
    }
}
