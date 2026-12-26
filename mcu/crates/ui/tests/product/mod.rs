//! A panel and settings of the Elite, 4, 4 Pro or Smartmi, for the tests beside this folder.
#![allow(dead_code)]

use purifier_core::{Mode, Settings};
use purifier_profiles::wire::Product;
use purifier_ui::art::{self, Art};
use purifier_ui::panel::ProductPanel;

pub fn panel(product: &'static Product) -> ProductPanel {
    let art: &'static Art = match product.wire.model {
        "zhimi.airp.meb1" => &art::ELITE,
        "zhimi.airp.mb5" => &art::FOUR,
        "zhimi.airp.vb4" => &art::FOUR_PRO,
        _ => &art::SMARTMI,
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
