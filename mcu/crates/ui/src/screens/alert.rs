//! The pictures with the warning triangle: a blocked fan, an open door or cover, an unread filter
//! tag, no controller slot. [`crate::Ui`] and [`crate::feedback`] draw them.

use crate::art::Art;
use crate::assets as a;
use crate::gfx::{Bitmap, bitmap, bitmap_moved, cut};
use display_core::{Framebuffer, WHITE};

/// The sign in the warning triangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// An exclamation mark.
    Alert,
    /// A question mark.
    Unknown,
}

/// The warning triangle, always in the same place, on a black edge one pixel wide.
pub(super) fn badge(fb: &mut Framebuffer, sign: Sign) {
    cut(fb, &a::BADGE_EDGE);
    let bm = match sign {
        Sign::Alert => &a::BADGE_ALERT,
        Sign::Unknown => &a::BADGE_UNKNOWN,
    };
    bitmap(fb, bm, WHITE);
}

/// An alert: a picture, moved by `dx`, and the triangle.
pub fn alert(fb: &mut Framebuffer, bm: &Bitmap, dx: i32, sign: Sign) {
    fb.clear(0);
    bitmap_moved(fb, bm, dx, 0, WHITE);
    badge(fb, sign);
}

/// A filter whose tag was not read.
pub fn filter_unknown(fb: &mut Framebuffer) {
    alert(fb, &a::FILTER, 24, Sign::Unknown);
}

/// The alert of an open door or cover. A model without the picture shows its other opening.
pub fn open(fb: &mut Framebuffer, art: &Art, cover: bool) {
    let (first, second) = if cover {
        (art.cover, art.door)
    } else {
        (art.door, art.cover)
    };
    alert(fb, first.or(second).unwrap_or(art.fan), 0, Sign::Alert);
}

/// No free controller slot: the Matter mark and the warning triangle.
pub fn no_slot(fb: &mut Framebuffer) {
    alert(fb, &a::MATTER_NO_SLOT, 0, Sign::Alert);
}
