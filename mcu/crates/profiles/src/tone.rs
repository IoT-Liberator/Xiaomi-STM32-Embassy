//! Tones of the 4 Pro as notes: frequency in Hz and duration in ms. 0 Hz is a
//! pause.

/// Pitch and duration.
pub type Note = (u16, u16);

/// Why the buzzer sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// A key, or a changed mode, level or brightness.
    Key,
    /// The filter door or the lid closed.
    Closed,
    /// Switched off, started switched off, or opened while off.
    Down,
    /// Switched on.
    Up,
    /// Child lock on or off. Not muted.
    Lock,
    /// A new controller image is offered.
    Update,
}

impl Tone {
    /// The notes in order.
    #[must_use]
    pub const fn notes(self) -> &'static [Note] {
        match self {
            Self::Key => &[(1760, 122)],
            Self::Closed => &[(1318, 122), (1046, 122)],
            Self::Down => &[(1568, 122), (1760, 122), (1976, 122)],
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
}
