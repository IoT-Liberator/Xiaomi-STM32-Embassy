use crate::{fmt::Buf, screens::ModeView};

/// Instructions specific to a physical panel. Omit unverified gestures.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hints {
    /// Lines below the fault code.
    pub fault: [&'static str; 2],
    /// Lines below the open door notice.
    pub door: [&'static str; 2],
}

/// UI projection of a product's capabilities. The controller remains the
/// authority on speeds, which are never stored in the renderer.
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    manual: bool,
    favorites: usize,
    /// Optional hardware-specific hints.
    pub hints: &'static Hints,
}

impl Profile {
    /// Original 3H behavior and key labels.
    pub const THREE_H: Self = Self {
        manual: true,
        favorites: 15,
        hints: &Hints {
            fault: ["Close door, hold touch 3 s", "to restart the fan"],
            door: ["Hold rear button 5 s", "to reset filter life"],
        },
    };

    /// Build from the presence of a manual speed table and number of
    /// addressable favorite levels. The default has no gesture hints.
    #[must_use]
    pub const fn new(manual: bool, favorites: usize) -> Self {
        Self {
            manual,
            favorites,
            hints: &Hints {
                fault: ["", ""],
                door: ["", ""],
            },
        }
    }

    /// Available modes in panel order. Favorite keeps the selected speed.
    #[must_use]
    pub const fn cycle(self) -> &'static [ModeView] {
        if self.manual {
            &ModeView::CYCLE
        } else {
            &[ModeView::Sleep, ModeView::Favorite(0), ModeView::Auto]
        }
    }

    pub(crate) const fn index(self, mode: ModeView) -> usize {
        if self.manual {
            mode.index()
        } else {
            match mode {
                ModeView::Sleep | ModeView::Level(_) => 0,
                ModeView::Favorite(_) => 1,
                ModeView::Auto => 2,
            }
        }
    }

    /// Mode preview for an accepted advance request.
    #[must_use]
    pub fn next_mode(self, mode: ModeView) -> ModeView {
        self.cycle()
            .get(self.index(mode) + 1)
            .copied()
            .unwrap_or(ModeView::Sleep)
    }

    /// Hide an unavailable level instead of displaying a spurious number.
    #[must_use]
    pub fn label(self, mode: ModeView) -> Buf<12> {
        match mode {
            ModeView::Favorite(n) if usize::from(n) >= self.favorites => {
                Buf::format(format_args!("Favorite"))
            }
            ModeView::Level(_) if !self.manual => Buf::format(format_args!("--")),
            _ => mode.label(),
        }
    }
}
