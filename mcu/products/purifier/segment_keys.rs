//! Actions of the two independently timed controls. GPIO pads and their
//! physical labels belong to the board. The scanner uses only logical order.

/// A completed short press.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tap {
    /// Start or stop the appliance.
    Power,
    /// Start when off, otherwise advance one mode.
    StartOrAdvance,
    /// Cycle through the normal, dim and off settings.
    Brightness,
    /// Advance one mode when powered.
    Advance,
    /// Temporarily light a dark display before accepting a mode change.
    WakeOrAdvance,
}

/// A long press may act on release or during the hold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hold {
    /// No action after the tap window.
    None,
    /// Stop on release once the tap window ends.
    PowerOff,
    /// Toggle child lock on release after this many milliseconds.
    ToggleLockOnRelease(u16),
    /// Unlock after this many milliseconds without another key held.
    UnlockWhileHeldAlone(u16),
}

/// One input and its two duration-dependent actions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Key {
    /// Action within the tap window.
    pub tap: Tap,
    /// Action for a longer press.
    pub hold: Hold,
}

/// Input order matches the two independent press trackers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyLayout {
    /// First electrical input.
    pub primary: Key,
    /// Second electrical input.
    pub secondary: Key,
    /// A shorter press is contact bounce.
    pub min_tap_ms: u16,
    /// First duration outside the tap window.
    pub tap_end_ms: u16,
}

impl KeyLayout {
    /// Combined power and mode control with a separate brightness selector.
    pub const COMBINED: Self = Self::pair(
        Key {
            tap: Tap::StartOrAdvance,
            hold: Hold::PowerOff,
        },
        Key {
            tap: Tap::Brightness,
            hold: Hold::None,
        },
    );
    /// Power and mode, with a lock toggle on release.
    pub const MODE_WITH_LOCK: Self = Self::pair(
        Self::POWER,
        Key {
            tap: Tap::Advance,
            hold: Hold::ToggleLockOnRelease(5_000),
        },
    );
    /// Power and mode, with a temporary display wake and a solo unlock.
    pub const MODE_WITH_WAKE: Self = Self::pair(
        Self::POWER,
        Key {
            tap: Tap::WakeOrAdvance,
            hold: Hold::UnlockWhileHeldAlone(7_000),
        },
    );
    const POWER: Key = Key {
        tap: Tap::Power,
        hold: Hold::None,
    };

    const fn pair(primary: Key, secondary: Key) -> Self {
        Self {
            primary,
            secondary,
            min_tap_ms: 30,
            tap_end_ms: 2_000,
        }
    }

    /// Look up an independently sampled input.
    pub const fn key(self, index: usize) -> Option<Key> {
        match index {
            0 => Some(self.primary),
            1 => Some(self.secondary),
            _ => None,
        }
    }

    /// A locked overlap must not leave a partial solo unlock in progress.
    pub const fn cancel_locked_overlap(self) -> bool {
        matches!(self.primary.hold, Hold::UnlockWhileHeldAlone(_))
            || matches!(self.secondary.hold, Hold::UnlockWhileHeldAlone(_))
    }
}
