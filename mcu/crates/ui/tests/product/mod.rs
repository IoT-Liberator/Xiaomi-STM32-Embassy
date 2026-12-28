//! Panels and settings for the five OLED purifiers.
#![allow(dead_code)]

use purifier_core::{Mode, Settings};
use purifier_profiles::Hardware;
use purifier_profiles::wire::Product;
use purifier_ui::art::{self, Art};
use purifier_ui::panel::ProductPanel;

pub fn panel(product: &'static Product) -> ProductPanel {
    let art: &'static Art = match product.model.hardware() {
        Hardware::Mb3 => &art::THREE_H,
        Hardware::Meb1 => &art::ELITE,
        Hardware::Mb5 => &art::FOUR,
        Hardware::Vb4 => &art::FOUR_PRO,
        Hardware::Za1 => &art::SMARTMI,
    };
    ProductPanel::new(product, art)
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
        purifier_core::Controller::for_profile(initial, product.speeds).unwrap(),
    )
}
