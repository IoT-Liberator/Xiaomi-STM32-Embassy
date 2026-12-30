//! Tones of the purifiers as notes: frequency in Hz and
//! duration in ms. 0 Hz is a pause.

/// Pitch and duration.
pub type Note = (u16, u16);

/// Pitch of the acknowledgement shared by the purifier panels.
pub const KEY_CHIRP_HZ: u16 = 2445;
/// Length of one acknowledgement on a non-decaying piezo.
pub const KEY_CHIRP_MS: u16 = 100;
const KEY_CHIRP: &[Note] = &[(KEY_CHIRP_HZ, KEY_CHIRP_MS)];

/// Waveforms sent to the PWM peripheral. The panel chooses the event and
/// applies the sound preference before looking up any notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundSet {
    /// A gated, fixed-frequency key acknowledgement.
    Chirp,
    /// Separate strike and pitch outputs. Leave time for the natural decay.
    StruckChime,
    /// Single pitch for alerts at 3171 Hz.
    HighPiezo,
    /// A PWM melody with timed rests.
    Melody,
    /// Single pitch for alerts at 2494 Hz.
    LowPiezo,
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
    pub const fn notes(self, sounds: SoundSet) -> &'static [Note] {
        match sounds {
            SoundSet::Chirp => KEY_CHIRP,
            SoundSet::StruckChime => self.strike(),
            SoundSet::HighPiezo => self.high_piezo(),
            SoundSet::Melody => self.melody(),
            SoundSet::LowPiezo => self.low_piezo(),
        }
    }

    const fn melody(self) -> &'static [Note] {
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

    const fn high_piezo(self) -> &'static [Note] {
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
    const fn strike(self) -> &'static [Note] {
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

    const fn low_piezo(self) -> &'static [Note] {
        const HZ: u16 = 2494;
        match self {
            Self::Key => KEY_CHIRP,
            Self::Up => &[(HZ, 100)],
            Self::Open => &[(HZ, 300)],
            Self::Closed => &[(HZ, 100), (0, 50), (HZ, 100)],
            Self::Down => &[(HZ, 200)],
            Self::Lock | Self::Update => KEY_CHIRP,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{SoundSet, Tone};

    #[test]
    fn oled_acknowledgements_share_the_pitch_and_keep_the_struck_chime_decay() {
        for sounds in [
            SoundSet::Chirp,
            SoundSet::HighPiezo,
            SoundSet::Melody,
            SoundSet::LowPiezo,
        ] {
            assert_eq!(Tone::Key.notes(sounds), &[(2445, 100)]);
        }
        assert_eq!(Tone::Key.notes(SoundSet::StruckChime), &[(2445, 1000)]);
    }

    #[test]
    fn startup_alerts_use_the_selected_pitch() {
        assert_eq!(Tone::Up.notes(SoundSet::HighPiezo), &[(3171, 100)]);
        assert_eq!(Tone::Up.notes(SoundSet::LowPiezo), &[(2494, 100)]);
    }
}
