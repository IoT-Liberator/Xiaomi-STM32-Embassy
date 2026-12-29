//! Tones of the purifiers as notes: frequency in Hz and
//! duration in ms. 0 Hz is a pause.

/// Pitch and duration.
pub type Note = (u16, u16);

/// Pitch of the acknowledgement shared by the purifier panels.
pub const KEY_CHIRP_HZ: u16 = 2445;
/// Length of one acknowledgement on a non-decaying piezo.
pub const KEY_CHIRP_MS: u16 = 100;
const KEY_CHIRP: &[Note] = &[(KEY_CHIRP_HZ, KEY_CHIRP_MS)];

/// The set of tones of a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    /// Xiaomi 3H, a fixed-pitch acknowledgement.
    ThreeH,
    /// Xiaomi Elite: a chime, struck once for each note, that dies away by itself.
    Elite,
    /// Xiaomi 4, fixed pitch for alerts.
    Four,
    /// Xiaomi 4 Pro.
    Pro,
    /// Smartmi, silent on host changes.
    Smartmi,
}

/// Why the buzzer sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A key, an identify request, or a changed mode, level or brightness.
    Key,
    /// A filter door or lid opened.
    Open,
    /// The filter door or the lid closed.
    Closed,
    /// Switched off or started switched off.
    Down,
    /// Switched on.
    Up,
    /// Child lock on or off.
    Lock,
    /// A new controller image is offered.
    Update,
}

impl Tone {
    /// The notes in order.
    #[must_use]
    pub const fn notes(self, voice: Voice) -> &'static [Note] {
        match voice {
            Voice::ThreeH => match self {
                Self::Key => KEY_CHIRP,
                _ => &[],
            },
            Voice::Elite => self.elite(),
            Voice::Four => self.four(),
            Voice::Pro => self.pro(),
            Voice::Smartmi => self.smartmi(),
        }
    }

    const fn pro(self) -> &'static [Note] {
        match self {
            Self::Key => KEY_CHIRP,
            Self::Closed => &[(1318, 122), (1046, 122)],
            Self::Down | Self::Open => &[(1568, 122), (1760, 122), (1976, 122)],
            Self::Up => &[
                (1318, 153),
                (1568, 153),
                (2093, 153),
                (1976, 153),
                (0, 153),
                (1568, 153),
            ],
            Self::Lock => &[(1976, 61), (0, 61), (1976, 61), (0, 61), (1976, 61)],
            Self::Update => &[(1976, 61), (0, 61), (1976, 61)],
        }
    }

    const fn four(self) -> &'static [Note] {
        const HZ: u16 = 3171;
        match self {
            Self::Key => KEY_CHIRP,
            Self::Up => &[(HZ, 100)],
            Self::Down | Self::Open => &[(HZ, 300)],
            Self::Closed | Self::Update => &[(HZ, 100), (0, 100), (HZ, 100)],
            Self::Lock => &[(HZ, 100), (0, 100), (HZ, 100), (0, 100), (HZ, 100)],
        }
    }

    /// The last note of each gets time to die away.
    const fn elite(self) -> &'static [Note] {
        match self {
            Self::Key => &[(KEY_CHIRP_HZ, 1000)],
            Self::Closed | Self::Lock | Self::Update => &[(2445, 1000)],
            Self::Open => &[(2747, 206), (2747, 206), (2747, 1000)],
            Self::Down => &[(2179, 156), (2445, 156), (2747, 1000)],
            Self::Up => &[
                (1832, 155),
                (2179, 155),
                (2907, 155),
                (2747, 280),
                (2179, 1000),
            ],
        }
    }

    const fn smartmi(self) -> &'static [Note] {
        const HZ: u16 = 2494;
        match self {
            Self::Key => KEY_CHIRP,
            Self::Up => &[(HZ, 100)],
            Self::Open => &[(HZ, 300)],
            Self::Closed => &[(HZ, 100), (0, 50), (HZ, 100)],
            Self::Down => &[(HZ, 200)],
            Self::Lock | Self::Update => &[],
        }
    }
}

/// Decides which tone a change of the unit gets.
#[derive(Clone, Copy, Debug)]
pub struct Speaker {
    voice: Voice,
}

impl Speaker {
    /// The tones of this model.
    #[must_use]
    pub const fn new(voice: Voice) -> Self {
        Self { voice }
    }
    /// The model's set.
    #[must_use]
    pub const fn voice(self) -> Voice {
        self.voice
    }
    /// The child lock's tone sounds with sounds switched off.
    #[must_use]
    pub const fn lock_is_loud(self) -> bool {
        matches!(self.voice, Voice::Four | Voice::Pro)
    }
    /// Changes of settings sound whoever made them, not only for a key.
    #[must_use]
    pub const fn follows_settings(self) -> bool {
        !matches!(self.voice, Voice::ThreeH | Voice::Smartmi)
    }
    /// An open contact has a tone of its own, and the unit that goes off behind it
    /// none.
    #[must_use]
    pub const fn announces_opening(self) -> bool {
        !matches!(self.voice, Voice::ThreeH | Voice::Pro)
    }
}

#[cfg(test)]
mod tests {
    use super::{Tone, Voice};

    #[test]
    fn oled_acknowledgements_share_the_pitch_and_keep_the_elite_decay() {
        for voice in [Voice::ThreeH, Voice::Four, Voice::Pro, Voice::Smartmi] {
            assert_eq!(Tone::Key.notes(voice), &[(2445, 100)]);
        }
        assert_eq!(Tone::Key.notes(Voice::Elite), &[(2445, 1000)]);
    }

    #[test]
    fn the_four_and_smartmi_startup_notes_keep_their_own_pitch() {
        assert_eq!(Tone::Up.notes(Voice::Four), &[(3171, 100)]);
        assert_eq!(Tone::Up.notes(Voice::Smartmi), &[(2494, 100)]);
    }
}
