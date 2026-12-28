//! The screens, each drawn whole into a cleared frame.
//!
//! All five OLED purifiers share them. Live readings select the main screen bar.
//! A [`crate::Profile`] supplies the pictures of the unit.

use crate::assets as a;
use crate::fmt::Buf;
use crate::gfx::{Bitmap, Style, bitmap, fill, text_centred};
use crate::ring::{Ring, STEPS};
use display_core::{Framebuffer, WHITE};

mod alert;
mod feedback;
mod main_screen;
mod pairing;
pub(crate) mod sources;
mod view;
pub(crate) use main_screen::with_sources;

pub use alert::{Sign, alert, filter_unknown, no_slot, open};
pub use feedback::{HoldIcon, brightness, child_lock, confirm, filter_life, hold, mode, resetting};
pub use main_screen::main_screen;
pub use pairing::{pairing, pairing_code};
pub use view::{
    BarKind, BarView, BrightnessView, Functions, MainView, ModeView, NetIcon, TempUnit,
};

/// Screen centre.
const CX: i32 = 64;

/// Gray levels of secondary marks. Digits, names and symbols are white.
mod level {
    pub const LABEL: u8 = 11;
    pub const UNIT: u8 = 13;
    pub const LINE: u8 = 8;
    pub const BAR_OFF: u8 = 4;
    pub const WIFI_LOCAL: u8 = 8;
    pub const WIFI_NONE: u8 = 7;
    pub const WIFI_WAITING: u8 = 5;
    pub const SUN_DIM: u8 = 10;
    pub const PERCENT: u8 = 11;
    pub const TIME: u8 = 11;
    pub const HINT: u8 = 12;
}

/// The turning ring of the boot logo.
const BOOT: Ring = Ring {
    x: 51,
    y: 34,
    radius: 22,
    width: 9,
};

/// A filled rectangle of `w` by `h` pixels.
fn block(fb: &mut Framebuffer, x: i32, y: i32, w: i32, h: i32, gray: u8) {
    fill(fb, x, y, x + w - 1, y + h - 1, gray);
}

/// A picture alone on the screen.
pub fn picture(fb: &mut Framebuffer, bm: &Bitmap) {
    fb.clear(0);
    bitmap(fb, bm, WHITE);
}

/// Firmware update in progress, with the percentage when known.
pub fn update(fb: &mut Framebuffer, percent: Option<u8>) {
    picture(fb, &a::UPDATE_ARROW);
    bitmap(fb, &a::UPDATE_BAR, WHITE);
    if let Some(p) = percent.map(|p| p.min(100)) {
        let w = (98 * i32::from(p) + 50) / 100;
        if w >= 4 {
            // Round ends, straight middle.
            block(fb, 17, 50, w - 4, 4, WHITE);
            for (x, h) in [(15, 2), (16, 4), (13 + w, 4), (14 + w, 2)] {
                block(fb, x, 52 - h / 2, 1, h, WHITE);
            }
        }
        let s = Buf::<6>::format(format_args!("{p}%"));
        text_centred(fb, Style::new(&a::UPDATE, WHITE), CX, 75, s.as_str());
    }
    let hint = Style::new(&a::LABEL, level::HINT);
    text_centred(fb, hint, CX, 91, "Do not unplug");
}

/// Boot logo `ms` after its start: it brightens for a second, then its ring turns.
pub fn boot(fb: &mut Framebuffer, ms: u32) {
    /// Bright end of the ring while it rests, 12 degrees.
    const REST: u32 = 17;
    let gray = u8::try_from((ms * 15 / 1000).min(15)).unwrap_or(WHITE);
    let turned = ms.saturating_sub(1000) % 1200 * u32::from(STEPS) / 1200;
    let head = (REST + turned) % u32::from(STEPS);
    fb.clear(0);
    bitmap(fb, &a::BOOT_LOGO, gray);
    BOOT.boot(fb, u16::try_from(head).unwrap_or(0), gray);
}

/// Identify: the Matter mark in a ring. The caller blinks it.
pub fn identify(fb: &mut Framebuffer) {
    picture(fb, &a::IDENTIFY_RING);
    bitmap(fb, &a::MATTER_IDENTIFY, WHITE);
}
