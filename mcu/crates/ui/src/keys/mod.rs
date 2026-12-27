//! Panel inputs. The shared tracker measures press durations using the key
//! layouts in `layout.rs`. Polled panels use [`crate::panel::Controls`]. The
//! 3H receives debounced edges and uses [`Panel`] for the gestures below.
//!
//! Stock gestures keep their stock durations and effects: touch short = next mode, touch held
//! 3 s = power, back short = brightness, both keys 5 s then release = pairing (network reset on
//! MIIO; also unlocks the child lock), both keys 15 s = factory reset. New gestures exist only
//! for new actions: back held 3–6 s = sound, back held 6–10 s = Matter code (with the MIIO extensions), door
//! open + back held 5 s = filter reset, fault screen + touch held 3 s = fan restart. The last two
//! wait for a confirming tap.
//!
//! [`Panel`] keeps the gesture state. The firmware feeds it debounced key edges and a tick (at
//! least every 100 ms while [`Panel::busy`]); it draws its feedback into [`crate::Ui`] and returns
//! [`Effect`]s for the control task to apply. Pure logic over a millisecond clock.
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod effects;
pub(crate) mod layout;
mod panel;
pub(crate) mod tracker;

pub use crate::Effect;
pub use effects::Effects;
pub use panel::Panel;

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
