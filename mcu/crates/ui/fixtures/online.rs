//! Initial screen shared by the gallery and the display transport tests.
use purifier_ui::{
    NetUi, Status,
    screens::{BrightnessView, Functions, ModeView, TempUnit},
};

pub fn status() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: TempUnit::Celsius,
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
