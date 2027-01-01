//! Panels and settings for the five OLED purifiers.
#![allow(dead_code)]

use purifier_core::{Mode, Settings};
use purifier_profiles::wire::Product;
use purifier_ui::panel::ProductPanel;

pub fn panel(product: &'static Product) -> ProductPanel {
    ProductPanel::new(product)
}

pub fn settings() -> Settings {
    Settings {
        power: true,
        mode: Mode::Auto,
        favorite_level: 0,
        fan_level: 1,
        brightness: 2,
        buzzer: true,
        child_lock: false,
    }
}

pub fn session(
    product: &'static Product,
    initial: Settings,
) -> (link_service::HostLink, purifier_core::Controller) {
    (
        link_service::HostLink::new(link_service::Identity::default(), 0, product.model),
        purifier_core::Controller::for_profile(
            initial,
            product.speeds,
            purifier_core::BRIGHTNESS_MAX,
        )
        .unwrap(),
    )
}

/// Replay timestamped input through the product's control-side entry point.
/// Keep audible acknowledgements separate from device actions.
pub struct KeyRig {
    pub panel: ProductPanel,
    pub link: link_service::HostLink,
    pub fault: bool,
    pub chirps: usize,
    pub plasma: usize,
}

use purifier_ui::panel::{Effect, Input};

impl KeyRig {
    pub fn new(product: &'static Product) -> Self {
        Self {
            panel: panel(product),
            link: session(product, settings()).0,
            fault: false,
            chirps: 0,
            plasma: 0,
        }
    }

    pub fn input(
        &mut self,
        now: u64,
        input: Input,
        ctl: &mut purifier_core::Controller,
    ) -> Option<Effect> {
        let mut action = None;
        for effect in self
            .panel
            .input(now, input, ctl, &mut self.link, false, self.fault)
            .iter()
        {
            if matches!(effect, Effect::Chirp | Effect::Beep) {
                self.chirps += 1;
            } else {
                assert!(action.replace(effect).is_none());
                self.plasma += usize::from(effect == Effect::Plasma);
            }
        }
        action
    }

    pub fn sample(
        &mut self,
        now: u64,
        mask: u8,
        ctl: &mut purifier_core::Controller,
    ) -> Option<Effect> {
        self.input(now, Input::Mask(Some(mask)), ctl)
    }

    pub fn gesture(
        &mut self,
        enabled: bool,
        id: u8,
        ctl: &mut purifier_core::Controller,
    ) -> Option<Effect> {
        if enabled {
            self.input(100, Input::Gesture(Some(id)), ctl)
        } else {
            self.panel.clear_gestures();
            None
        }
    }
}
