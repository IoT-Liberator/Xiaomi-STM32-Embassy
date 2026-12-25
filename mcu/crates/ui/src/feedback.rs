//! The answer to a key: held gestures, new settings, confirmations and short notes, what each
//! is called, how long it stays and which screen it gets. The input layer of a firmware makes
//! them, [`crate::Ui::show`] puts them on top of the other screens.

use crate::Profile;
use crate::assets as a;
use crate::screens::{self, BrightnessView, HoldIcon, ModeView};
use display_core::Framebuffer;

/// Safety limit for feedback that the input layer forgets to clear.
pub const HOLD_LIMIT_MS: u64 = 30_000;

/// Held gestures, as named on the ring screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldAction {
    /// Touch held: power on.
    PowerOn,
    /// Touch held: power off.
    PowerOff,
    /// Back button 3–6 s: the state releasing sets.
    Sound(bool),
    /// Back button 6–10 s (with the MIIO extensions).
    MatterCode,
    /// Both keys 5 s with the MIIO extensions; `unlock` with the child lock on.
    Pairing {
        /// The child lock is on and comes off too.
        unlock: bool,
    },
    /// Both keys 5 s on MIIO.
    NetworkReset {
        /// The child lock is on and comes off too.
        unlock: bool,
    },
    /// Both keys past 5 s.
    FactoryReset,
    /// Child lock on or off.
    Lock(bool),
    /// Door open, back button 5 s.
    ResetFilter,
    /// Fault screen, touch 3 s.
    RestartFan,
}

impl HoldAction {
    /// Name below the ring.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::PowerOn => "Power on",
            Self::PowerOff => "Power off",
            Self::Sound(true) => "Sound on",
            Self::Sound(false) => "Sound off",
            Self::MatterCode => "Matter code",
            Self::Pairing { unlock: false } => "Pairing",
            Self::Pairing { unlock: true } => "Unlock + pairing",
            Self::NetworkReset { unlock: false } => "Network reset",
            Self::NetworkReset { unlock: true } => "Unlock + reset",
            Self::FactoryReset => "Factory reset",
            Self::Lock(true) => "Child lock",
            Self::Lock(false) => "Unlock",
            Self::ResetFilter => "Reset filter",
            Self::RestartFan => "Restart fan",
        }
    }

    fn icon(self, profile: Profile, countdown: Option<u8>) -> HoldIcon {
        let picture = match self {
            Self::PowerOn | Self::PowerOff => &a::POWER,
            Self::Sound(true) => &a::SOUND_ON,
            Self::Sound(false) => &a::SOUND_OFF,
            Self::MatterCode => &a::MATTER_HOLD,
            Self::Pairing { unlock: false } => &a::PAIRING,
            Self::Pairing { unlock: true } => return HoldIcon::Unlock(&a::PAIRING),
            Self::NetworkReset { unlock: false } => &a::NETWORK_RESET,
            Self::NetworkReset { unlock: true } => return HoldIcon::Unlock(&a::NETWORK_RESET),
            Self::FactoryReset => return HoldIcon::Countdown(countdown.unwrap_or(0)),
            Self::Lock(true) => &a::LOCK_HOLD,
            Self::Lock(false) => &a::UNLOCK_HOLD,
            Self::ResetFilter => &a::FILTER_SMALL,
            Self::RestartFan => profile.art.fan_small,
        };
        HoldIcon::Picture(picture)
    }

    /// Whether this feedback stays up over the fault or door screen.
    #[must_use]
    pub const fn over_fault(self) -> bool {
        matches!(
            self,
            Self::FactoryReset | Self::ResetFilter | Self::RestartFan
        )
    }
}

/// New actions that need a tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    /// Filter life back to 100 %.
    ResetFilter,
    /// Clear the motor fault latch.
    RestartFan,
}

/// Functions with a screen of their own when they are switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    /// Ionizer.
    Ionizer,
    /// Plasma.
    Plasma,
    /// UV lamp.
    Uv,
}

/// Short screens after an action or a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Released early or not confirmed (1 s).
    Cancelled,
    /// Sound switched (1 s).
    Sound {
        /// New state.
        on: bool,
    },
    /// A function switched (2 s).
    Function {
        /// Which one.
        function: Function,
        /// New state.
        on: bool,
    },
    /// Child lock on, or a touch it refused (2 s).
    ChildLock,
    /// Child lock off (2 s).
    Unlocked,
    /// Refused: no controller slot left (2 s).
    NoControllerSlot,
    /// Factory reset running; stays until the restart.
    Resetting,
    /// Filter life, at power on and after a filter reset (3 s).
    FilterLife(u8),
    /// No filter tag read (3 s).
    FilterUnknown,
}

impl Note {
    const fn duration_ms(self) -> u64 {
        match self {
            Self::Cancelled | Self::Sound { .. } => 1_000,
            Self::ChildLock | Self::Unlocked | Self::Function { .. } | Self::NoControllerSlot => {
                2_000
            }
            Self::FilterLife(_) | Self::FilterUnknown => 3_000,
            Self::Resetting => 60_000,
        }
    }

    const fn over_fault(self) -> bool {
        !matches!(
            self,
            Self::Sound { .. } | Self::Function { .. } | Self::FilterLife(_) | Self::FilterUnknown
        )
    }
}

/// Feedback from the input layer, drawn above everything but the update screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// The new mode after a short touch (2 s after the last one).
    Mode(ModeView),
    /// Brightness after a short press of the back button (2 s).
    Brightness(BrightnessView),
    /// Held gesture with the ring filled to `steps` of [`crate::ring::STEPS`].
    Hold {
        /// Action applied on release.
        action: HoldAction,
        /// Ring fill.
        steps: u16,
        /// Seconds left, shown inside the ring.
        countdown: Option<u8>,
    },
    /// Waiting for the confirming tap.
    Confirm {
        /// What the tap confirms.
        action: ConfirmAction,
        /// Time left, in steps of [`crate::ring::STEPS`].
        steps: u16,
    },
    /// A short message.
    Note(Note),
}

impl Overlay {
    pub(crate) const fn duration_ms(self) -> u64 {
        match self {
            Self::Mode(_) | Self::Brightness(_) => 2_000,
            Self::Hold { .. } | Self::Confirm { .. } => HOLD_LIMIT_MS,
            Self::Note(n) => n.duration_ms(),
        }
    }

    pub(crate) const fn over_fault(self) -> bool {
        match self {
            Self::Mode(_) | Self::Brightness(_) => false,
            Self::Hold { action, .. } => action.over_fault(),
            Self::Confirm { .. } => true,
            Self::Note(n) => n.over_fault(),
        }
    }
}

pub(crate) fn draw_overlay(fb: &mut Framebuffer, o: Overlay, profile: Profile) {
    let art = profile.art;
    match o {
        Overlay::Mode(m) => screens::mode(fb, m),
        Overlay::Brightness(b) => screens::brightness(fb, b),
        Overlay::Hold {
            action,
            steps,
            countdown,
        } => screens::hold(fb, action.title(), action.icon(profile, countdown), steps),
        Overlay::Confirm { action, steps } => match action {
            ConfirmAction::ResetFilter => screens::confirm(fb, &a::FILTER, 14, steps),
            ConfirmAction::RestartFan => screens::confirm(fb, art.fan, 0, steps),
        },
        Overlay::Note(n) => match n {
            Note::Cancelled => screens::picture(fb, &a::CANCELLED),
            Note::Sound { on: true } => screens::picture(fb, &a::SPEAKER),
            Note::Sound { on: false } => screens::picture(fb, &a::SPEAKER_OFF),
            Note::Function { function, on } => {
                let pair = match function {
                    Function::Ionizer => art.ion,
                    Function::Plasma => art.plasma,
                    Function::Uv => art.uv,
                };
                match pair {
                    Some([off, lit]) => screens::picture(fb, if on { lit } else { off }),
                    None => fb.clear(0),
                }
            }
            Note::ChildLock => screens::child_lock(fb, true),
            Note::Unlocked => screens::child_lock(fb, false),
            Note::NoControllerSlot => screens::no_slot(fb),
            Note::Resetting => screens::resetting(fb),
            Note::FilterLife(p) => screens::filter_life(fb, p),
            Note::FilterUnknown => screens::filter_unknown(fb),
        },
    }
}
