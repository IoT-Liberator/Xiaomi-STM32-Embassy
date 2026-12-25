//! The answers to a key: a held gesture, a new mode or brightness, the child lock, the filter's
//! life. [`crate::feedback`] chooses among them.

use super::alert::{Sign, badge};
use super::view::{BrightnessView, ModeView};
use super::{CX, block, level, picture};
use crate::assets as a;
use crate::fmt::Buf;
use crate::gfx::{Bitmap, Style, bitmap, bitmap_moved, text, text_centred};
use crate::ring::{Ring, STEPS};
use display_core::{Framebuffer, WHITE};

/// Ring of a held gesture.
const HOLD: Ring = Ring {
    x: 64,
    y: 36,
    radius: 32,
    width: 4,
};
/// Ring of a confirmation, where alerts have their triangle.
const CONFIRM: Ring = Ring {
    x: 107,
    y: 74,
    radius: 17,
    width: 3,
};

/// The name under a large symbol.
fn name(fb: &mut Framebuffer, s: &str) {
    text_centred(fb, Style::new(&a::NAME, WHITE), CX, 91, s);
}

/// The new mode: its symbol, large, and its name.
pub fn mode(fb: &mut Framebuffer, mode: ModeView) {
    fb.clear(0);
    let symbol = match mode {
        ModeView::Auto => &a::MODE_BIG_AUTO,
        ModeView::Sleep => &a::MODE_BIG_SLEEP,
        ModeView::Level(1) => &a::MODE_BIG_LEVEL_1,
        ModeView::Level(2) => &a::MODE_BIG_LEVEL_2,
        ModeView::Level(_) => &a::MODE_BIG_LEVEL_3,
        ModeView::Favorite(_) => &a::MODE_BIG_FAVORITE,
    };
    bitmap(fb, &a::MODE_BIG_RING, WHITE);
    bitmap(fb, symbol, WHITE);
    name(fb, mode.name());
}

/// The new brightness: a sun and two steps.
pub fn brightness(fb: &mut Framebuffer, b: BrightnessView) {
    fb.clear(0);
    let (sun, gray, lit) = match b {
        BrightnessView::Off => (&a::SUN_OFF, WHITE, 0),
        BrightnessView::Dim => (&a::SUN, level::SUN_DIM, 1),
        BrightnessView::Bright => (&a::SUN, WHITE, 2),
    };
    bitmap(fb, sun, gray);
    for i in 0..2 {
        let gray = if i < lit { WHITE } else { level::BAR_OFF };
        bitmap_moved(fb, &a::SUN_BAR, 20 * i, 0, gray);
    }
}

/// The padlock, closed or open, and its name.
pub fn child_lock(fb: &mut Framebuffer, on: bool) {
    picture(fb, if on { &a::LOCK_BIG } else { &a::LOCK_BIG_OPEN });
    name(fb, if on { "Child lock" } else { "Unlocked" });
}

/// The action inside the ring of a held gesture.
#[derive(Clone, Copy, Debug)]
pub enum HoldIcon {
    /// A picture.
    Picture(&'static Bitmap),
    /// A picture with an open padlock beside the ring: the hold takes the child lock off too.
    Unlock(&'static Bitmap),
    /// Seconds left.
    Countdown(u8),
}

/// A held gesture: the ring filled to `steps`, the action inside it and its name below.
pub fn hold(fb: &mut Framebuffer, title: &str, icon: HoldIcon, steps: u16) {
    fb.clear(0);
    HOLD.draw(fb, steps);
    match icon {
        HoldIcon::Picture(bm) => bitmap(fb, bm, WHITE),
        HoldIcon::Unlock(bm) => {
            bitmap(fb, bm, WHITE);
            bitmap(fb, &a::UNLOCK, WHITE);
        }
        HoldIcon::Countdown(secs) => {
            let s = Buf::<4>::format(format_args!("{secs}"));
            text_centred(fb, Style::new(&a::PERCENT, WHITE), CX, 47, s.as_str());
        }
    }
    text_centred(fb, Style::new(&a::TITLE, WHITE), CX, 89, title);
}

/// An action that waits for a tap: its picture and a ring that empties.
pub fn confirm(fb: &mut Framebuffer, bm: &Bitmap, dx: i32, steps: u16) {
    fb.clear(0);
    bitmap_moved(fb, bm, dx, 0, WHITE);
    CONFIRM.clear(fb, 3);
    CONFIRM.draw(fb, steps);
    bitmap(fb, &a::RESTART_SMALL, WHITE);
}

/// Factory reset running.
pub fn resetting(fb: &mut Framebuffer) {
    let steps = STEPS * 3 / 10;
    hold(fb, "Resetting", HoldIcon::Picture(&a::RESTART), steps);
}

/// Filter life. A worn filter has the warning triangle.
pub fn filter_life(fb: &mut Framebuffer, percent: u8) {
    let p = percent.min(100);
    picture(fb, &a::FILTER);
    bitmap(fb, &a::FILTER_BAR, WHITE);
    let h = (58 * i32::from(p) + 50) / 100;
    block(fb, 63, 77 - h, 5, h, WHITE);
    let font = if p < 100 {
        &a::PERCENT
    } else {
        &a::PERCENT_100
    };
    let s = Buf::<4>::format(format_args!("{p}"));
    let end = text(fb, Style::new(font, WHITE).tracked(-1), 73, 57, s.as_str());
    let sign = Style::new(&a::PERCENT_SIGN, level::PERCENT);
    text(fb, sign, end + 1, 58, "%");
    if p == 0 {
        badge(fb, Sign::Alert);
    }
}
