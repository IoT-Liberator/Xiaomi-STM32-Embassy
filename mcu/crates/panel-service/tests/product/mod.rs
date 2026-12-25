//! A panel and settings of the Elite, 4, 4 Pro or Smartmi, for the tests beside this folder.
#![allow(dead_code)]

use panel_service::ProductPanel;
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::Product;
use purifier_ui::art::{self, Art};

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
