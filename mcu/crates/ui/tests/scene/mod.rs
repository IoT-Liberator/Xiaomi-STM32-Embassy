//! A purifier in its everyday state, and one frame of it. Used by the tests beside this folder.
#![allow(dead_code)]

use drv_ssd1327::{Brightness, Framebuffer};
use purifier_ui::screens::{BrightnessView, Functions, ModeView};
use purifier_ui::{HoldAction, NetUi, Status, Ui};

pub const PAYLOAD: &str = "MT:Y.K9042C00KA0648G00";

pub const MANUAL: &str = "34970112332";

pub fn st() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: purifier_ui::screens::TempUnit::Celsius,
        rh: Some(45),
        net: NetUi::Online,
        child_lock: false,
        door_open: false,
        cover_open: false,
        functions: Functions::default(),
        secondary: None,
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
        original: false,
        air: Default::default(),
    }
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
