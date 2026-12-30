//! Timestamped presses, gesture effects and shared settings cycles on all
//! purifiers. The product maps a transition to an effect. Interlocks are
//! checked before applying power and independently by the motor supervisor.
mod tracker;
pub use tracker::{Event, Press};
mod effect;
use crate::settings::{FAN_LEVEL_MAX, FAN_LEVEL_MIN, Mode, Request, Settings};
pub use effect::Effect;

/// Settings requests for one key action, applied in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Action {
    /// First request.
    pub first: Option<Request>,
    /// Second request, applied after the first.
    pub second: Option<Request>,
}
impl Action {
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

/// The step after the one the settings are on.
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

/// Next step of the mode cycle, without Manual where the model has none.
#[must_use]
pub fn next_mode_for(ctl: &crate::Controller) -> Action {
    next_in_cycle(ctl.settings(), ctl.has_manual())
}

/// Next brightness: bright, dim, off, bright.
#[must_use]
pub fn next_brightness(s: Settings) -> Action {
    Action::one(Request::SetBrightness(match s.brightness {
        0 => 2,
        b => b.saturating_sub(1),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Controller, Settings};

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
    fn apply(ctl: &mut Controller, action: Action) {
        for request in action.requests() {
            assert!(ctl.apply(request).is_ok());
        }
    }

    #[test]
    fn the_mode_cycle_has_the_order_of_the_original() {
        let mut ctl = Controller::new(on(Mode::Sleep, 1), None);
        let mut seen = [(Mode::Sleep, 0u8); 7];
        for slot in &mut seen {
            let s = ctl.settings();
            let level = if s.mode == Mode::Manual {
                s.fan_level
            } else {
                0
            };
            *slot = (s.mode, level);
            let next = next_mode_for(&ctl);
            apply(&mut ctl, next);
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
    fn the_brightness_goes_bright_dim_off() {
        let mut ctl = Controller::new(on(Mode::Auto, 1), None);
        let mut seen = [0u8; 4];
        for slot in &mut seen {
            *slot = ctl.settings().brightness;
            let next = next_brightness(ctl.settings());
            apply(&mut ctl, next);
        }
        assert_eq!(seen, [2, 1, 0, 2]);
    }
}
