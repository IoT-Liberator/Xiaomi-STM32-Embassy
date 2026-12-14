//! Drawing primitives on a [`Framebuffer`]: glyphs, prerendered bitmaps and rectangles.
//!
//! Everything antialiased comes prerendered as 4-bit coverage ([`crate::assets`]). Drawing
//! scales the coverage by a gray level and keeps the lighter of the old and new pixel, as the
//! mockups do, so overlapping shapes never darken each other.

use display_core::{Framebuffer, HEIGHT, WHITE, WIDTH};

/// One glyph: 4-bit coverage rows, left pixel in the high nibble.
#[derive(Debug)]
pub struct Glyph {
    /// The character.
    pub ch: char,
    /// Offset of the bitmap from the pen position.
    pub left: i8,
    /// Height of the bitmap top above the baseline.
    pub top: i8,
    /// Bitmap width.
    pub w: u8,
    /// Bitmap height.
    pub h: u8,
    /// Pen advance, whole pixels.
    pub adv: u8,
    /// Coverage rows of `ceil(w / 2)` bytes.
    pub data: &'static [u8],
}

/// A prerendered font at one size; glyphs sorted by character.
#[derive(Debug)]
pub struct Font {
    /// Baseline below the top of the text box.
    pub ascent: i8,
    /// The glyphs, sorted by `ch`.
    pub glyphs: &'static [Glyph],
}

impl Font {
    /// The glyph of `ch`, if generated.
    #[must_use]
    pub fn glyph(&self, ch: char) -> Option<&Glyph> {
        self.glyphs
            .binary_search_by(|g| g.ch.cmp(&ch))
            .ok()
            .and_then(|i| self.glyphs.get(i))
    }

    /// Width of `s` in pixels: the sum of the advances. Missing characters count as zero.
    #[must_use]
    pub fn measure(&self, s: &str) -> i32 {
        s.chars()
            .filter_map(|c| self.glyph(c))
            .map(|g| i32::from(g.adv))
            .sum()
    }

    /// Whether every character of `s` was generated.
    #[must_use]
    pub fn covers(&self, s: &str) -> bool {
        s.chars().all(|c| self.glyph(c).is_some())
    }
}

/// A prerendered bitmap with its default position on screen.
#[derive(Debug)]
pub struct Bitmap {
    /// Default left edge.
    pub x: i16,
    /// Default top edge.
    pub y: i16,
    /// Width.
    pub w: u16,
    /// Height.
    pub h: u16,
    /// Coverage rows of `ceil(w / 2)` bytes.
    pub data: &'static [u8],
}

/// Coverage after a gamma of about 0.6: the panel's gray table is linear in drive time, so
/// antialiased edges at their raw coverage make thin strokes look faint (bench, 2026-12-04).
const fn boost(c: u8) -> u8 {
    match c {
        0 => 0,
        1 => 3,
        2 => 5,
        3 => 6,
        4 => 7,
        5 => 8,
        6 | 7 => 9,
        8 => 10,
        9 => 11,
        10 => 12,
        11 | 12 => 13,
        13 => 14,
        _ => WHITE,
    }
}

/// Coverage `c` (0–15), boosted, scaled by gray `level` (0–15), rounded.
#[must_use]
pub const fn scale(c: u8, level: u8) -> u8 {
    let c = if c > WHITE { WHITE } else { c };
    let c = boost(c);
    let l = if level > WHITE { WHITE } else { level };
    ((c as u16 * l as u16 + 7) / 15) as u8
}

/// Lighten the pixel at `(x, y)` to `gray`; outside the frame nothing happens.
pub fn lighten(fb: &mut Framebuffer, x: i32, y: i32, gray: u8) {
    let (Ok(px), Ok(py)) = (u16::try_from(x), u16::try_from(y)) else {
        return;
    };
    if let Some(old) = fb.get(px, py)
        && gray > old
    {
        fb.set(px, py, gray);
    }
}

/// Overwrite the pixel at `(x, y)`; outside the frame nothing happens.
pub fn put(fb: &mut Framebuffer, x: i32, y: i32, gray: u8) {
    if let (Ok(px), Ok(py)) = (u16::try_from(x), u16::try_from(y)) {
        fb.set(px, py, gray);
    }
}

/// Coverage at `(col, row)` of a packed 4-bit pixmap with `w` columns.
#[must_use]
pub fn coverage(data: &[u8], w: u16, col: u16, row: u16) -> u8 {
    let stride = usize::from(w.div_ceil(2));
    let index = usize::from(row) * stride + usize::from(col / 2);
    data.get(index).map_or(0, |b| {
        if col.is_multiple_of(2) {
            b >> 4
        } else {
            b & 0x0F
        }
    })
}

fn draw_pixmap(fb: &mut Framebuffer, x: i32, y: i32, w: u16, h: u16, data: &[u8], level: u8) {
    for row in 0..h {
        for col in 0..w {
            let c = coverage(data, w, col, row);
            if c != 0 {
                lighten(fb, x + i32::from(col), y + i32::from(row), scale(c, level));
            }
        }
    }
}

/// Draw a bitmap at its own position, scaled by `level`.
pub fn bitmap(fb: &mut Framebuffer, bm: &Bitmap, level: u8) {
    bitmap_at(fb, bm, i32::from(bm.x), i32::from(bm.y), level);
}

/// Draw a bitmap with its top-left corner at `(x, y)`.
pub fn bitmap_at(fb: &mut Framebuffer, bm: &Bitmap, x: i32, y: i32, level: u8) {
    draw_pixmap(fb, x, y, bm.w, bm.h, bm.data, level);
}

/// Draw `s` with the top of its text box at `y` and the pen starting at `x`. Returns the pen
/// position after the last character.
pub fn text(fb: &mut Framebuffer, font: &Font, x: i32, y: i32, s: &str, level: u8) -> i32 {
    let base = y + i32::from(font.ascent);
    let mut pen = x;
    for ch in s.chars() {
        let Some(g) = font.glyph(ch) else { continue };
        draw_pixmap(
            fb,
            pen + i32::from(g.left),
            base - i32::from(g.top),
            u16::from(g.w),
            u16::from(g.h),
            g.data,
            level,
        );
        pen += i32::from(g.adv);
    }
    pen
}

/// Left edge that centres a run of width `w` on `cx2 / 2` (half-pixel centre), rounding half up.
#[must_use]
pub const fn centre_left(cx2: i32, w: i32) -> i32 {
    (cx2 - w + 1).div_euclid(2)
}

/// Draw `s` centred on `cx2 / 2`.
pub fn text_centred(fb: &mut Framebuffer, font: &Font, cx2: i32, y: i32, s: &str, level: u8) {
    let x = centre_left(cx2, font.measure(s));
    text(fb, font, x, y, s, level);
}

/// Draw `s` with its right edge at `right`.
pub fn text_right(fb: &mut Framebuffer, font: &Font, right: i32, y: i32, s: &str, level: u8) {
    text(fb, font, right - font.measure(s), y, s, level);
}

/// Fill the rectangle with corners `(x0, y0)` and `(x1, y1)`, both inclusive.
pub fn fill(fb: &mut Framebuffer, x0: i32, y0: i32, x1: i32, y1: i32, gray: u8) {
    for y in y0.max(0)..=y1.min(i32::from(HEIGHT) - 1) {
        for x in x0.max(0)..=x1.min(i32::from(WIDTH) - 1) {
            put(fb, x, y, gray);
        }
    }
}

/// One-pixel outline of the rectangle with corners `(x0, y0)` and `(x1, y1)`, inclusive.
pub fn outline(fb: &mut Framebuffer, x0: i32, y0: i32, x1: i32, y1: i32, gray: u8) {
    fill(fb, x0, y0, x1, y0, gray);
    fill(fb, x0, y1, x1, y1, gray);
    fill(fb, x0, y0, x0, y1, gray);
    fill(fb, x1, y0, x1, y1, gray);
}

/// Replace every pixel `v` by `15 - v`.
pub fn invert(fb: &mut Framebuffer) {
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            if let Some(v) = fb.get(x, y) {
                fb.set(x, y, WHITE - v);
            }
        }
    }
}

/// Move the whole picture by `(dx, dy)` in place; uncovered pixels become black.
pub fn shift(fb: &mut Framebuffer, dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    let (w, h) = (i32::from(WIDTH), i32::from(HEIGHT));
    // Walk away from the direction of movement so that every source pixel is read before it
    // is overwritten.
    for j in 0..h {
        let y = if dy > 0 { h - 1 - j } else { j };
        for i in 0..w {
            let x = if dx > 0 { w - 1 - i } else { i };
            let (sx, sy) = (x - dx, y - dy);
            let v = match (u16::try_from(sx), u16::try_from(sy)) {
                (Ok(sx), Ok(sy)) => fb.get(sx, sy).unwrap_or(0),
                _ => 0,
            };
            put(fb, x, y, v);
        }
    }
}
