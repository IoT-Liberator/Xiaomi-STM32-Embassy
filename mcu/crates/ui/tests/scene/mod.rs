//! A purifier in its everyday state, and one frame of it. Used by the tests beside this folder.
#![allow(dead_code)]

use drv_ssd1327::{Brightness, Framebuffer};
use purifier_profiles::{
    BufferedModel,
    wire::{Product, product},
};
use purifier_ui::{HoldAction, Profile, Status, Ui};

#[path = "../../fixtures/online.rs"]
mod online;
pub use online::status as st;

pub const PAYLOAD: &str = "MT:Y.K9042C00KA0648G00";

pub const MANUAL: &str = "34970112332";

pub fn products() -> impl Iterator<Item = &'static Product> {
    BufferedModel::ALL.into_iter().map(product)
}

/// Render common scenes with each product's actual artwork and mode list.
pub fn profiles() -> impl Iterator<Item = Profile> {
    products().map(Profile::for_product)
}

pub fn frame(ui: &mut Ui, now: u64, s: &Status) -> (Framebuffer, Brightness) {
    let mut fb = Framebuffer::new();
    let f = ui.render(now, s, &mut fb);
    (fb, f.brightness)
}

pub fn same(a: &Framebuffer, b: &Framebuffer) -> bool {
    a.bytes() == b.bytes()
}

pub const HOLDS: [HoldAction; 14] = [
    HoldAction::PowerOn,
    HoldAction::PowerOff,
    HoldAction::Sound(true),
    HoldAction::Sound(false),
    HoldAction::MatterCode,
    HoldAction::Pairing { unlock: false },
    HoldAction::Pairing { unlock: true },
    HoldAction::NetworkReset { unlock: false },
    HoldAction::NetworkReset { unlock: true },
    HoldAction::FactoryReset,
    HoldAction::Lock(true),
    HoldAction::Lock(false),
    HoldAction::ResetFilter,
    HoldAction::RestartFan,
];
