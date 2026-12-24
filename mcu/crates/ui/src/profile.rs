use crate::{
    art::{Art, THREE_H},
    screens::{BarKind, ModeView},
};

/// UI projection of a product's capabilities. The controller remains the
/// authority on speeds, which are never stored in the renderer.
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    manual: bool,
    /// What the bar on the main screen measures.
    pub bar: BarKind,
    /// The pictures of the unit.
    pub art: &'static Art,
}

impl Profile {
    /// Air Purifier 3H.
    pub const THREE_H: Self = Self::new(true, BarKind::Pm25, &THREE_H);

    /// Build from the presence of a manual speed table, the reading of the
    /// bar and the pictures of the unit.
    #[must_use]
    pub const fn new(manual: bool, bar: BarKind, art: &'static Art) -> Self {
        Self { manual, bar, art }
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

    const fn index(self, mode: ModeView) -> usize {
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
}
