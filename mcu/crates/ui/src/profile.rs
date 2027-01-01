use crate::{art::Art, screens::ModeView};

/// UI projection of a product's capabilities. The controller remains the
/// authority on speeds, which are never stored in the renderer.
#[derive(Clone, Copy, Debug)]
pub struct Profile {
    manual: bool,
    /// The pictures of the unit.
    pub art: &'static Art,
}

impl Profile {
    /// Build from the presence of a manual speed table and the pictures of the unit.
    #[must_use]
    pub const fn new(manual: bool, art: &'static Art) -> Self {
        Self { manual, art }
    }

    /// The product selects artwork and speed capabilities together.
    ///
    /// # Panics
    ///
    /// Panics if the product asks for artwork excluded from the build.
    #[must_use]
    #[allow(clippy::panic)]
    pub const fn for_product(product: &'static purifier_profiles::wire::Product) -> Self {
        use crate::art;
        use purifier_profiles::catalogue::Artwork;
        let art = match product.panel.artwork {
            #[cfg(artwork = "ThreeH")]
            Artwork::ThreeH => &art::THREE_H,
            #[cfg(artwork = "Elite")]
            Artwork::Elite => &art::ELITE,
            #[cfg(artwork = "Four")]
            Artwork::Four => &art::FOUR,
            #[cfg(artwork = "FourPro")]
            Artwork::FourPro => &art::FOUR_PRO,
            #[cfg(artwork = "Smartmi")]
            Artwork::Smartmi => &art::SMARTMI,
            #[cfg(target_arch = "arm")]
            #[allow(unreachable_patterns)]
            _ => panic!("product artwork excluded from this build"),
        };
        Self::new(product.speeds.manual_rpm.is_some(), art)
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

/// The same product selects gestures, hardware and the controller's speeds.
/// Host tests supply a product reference. A firmware's selector is fixed at
/// compile time so it can discard gestures that no wired key can produce.
pub trait PanelProfile {
    /// Immutable product profile for the lifetime of the panel.
    fn product(&self) -> &'static purifier_profiles::wire::Product;
}

impl PanelProfile for &'static purifier_profiles::wire::Product {
    fn product(&self) -> &'static purifier_profiles::wire::Product {
        self
    }
}
