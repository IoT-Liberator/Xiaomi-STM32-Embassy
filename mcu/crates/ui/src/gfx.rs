//! Drawing primitives on a [`Framebuffer`]: glyphs, prerendered bitmaps, discs and rectangles.
//!
//! Everything antialiased but rings comes prerendered as 4-bit gray ([`crate::assets`]). Drawing
//! scales it by a gray level and keeps the lighter of the old and new pixel, so overlapping
//! shapes never darken each other.

use crate::ink::{INK, MODEL};
use display_core::{Framebuffer, HEIGHT, WHITE, WIDTH};

/// Prerendered gray levels in [`crate::ink`], the stream of all pictures.
///
/// It is written with an arithmetic coder: LZMA's range coder with probabilities that do not
/// change, one byte each. A pixel is one bit for black, a second one for white and four of
/// gray. The pixels to its left and above choose the probabilities.
#[derive(Clone, Copy, Debug)]
pub struct Pixels {
    /// Width.
    pub w: u8,
    /// Height.
    pub h: u8,
    /// Where the picture begins in the stream.
    pub at: u16,
}

/// Reads bits out of the stream.
struct Coder {
    rest: core::slice::Iter<'static, u8>,
    range: u32,
    code: u32,
}

impl Coder {
    fn new(at: u16) -> Self {
        let mut new = Self {
            rest: INK.get(usize::from(at)..).unwrap_or(&[]).iter(),
            range: u32::MAX,
            code: 0,
        };
        for _ in 0..4 {
            new.code = new.code << 8 | new.byte();
        }
        new
    }

    fn byte(&mut self) -> u32 {
        self.rest.next().copied().unwrap_or(0).into()
    }

    /// The next bit. Its probability is the `index`th.
    fn bit(&mut self, index: usize) -> bool {
        let share = MODEL.get(index).copied().unwrap_or(128);
        let bound = (self.range >> 8).wrapping_mul(share.into());
        let one = self.code >= bound;
        if one {
            self.code = self.code.wrapping_sub(bound);
            self.range = self.range.wrapping_sub(bound);
        } else {
            self.range = bound;
        }
        while self.range < 1 << 24 {
            self.range <<= 8;
            self.code = self.code << 8 | self.byte();
        }
        one
    }
}

/// Four kinds of gray around a pixel: black, dark, light, white.
const fn kind(v: u8) -> usize {
    match v {
        0 => 0,
        1..8 => 1,
        8..15 => 2,
        _ => 3,
    }
}

impl Pixels {
    /// Call `f` with the column, row and gray of every pixel that is not black.
    fn each(self, mut f: impl FnMut(i32, i32, u8)) {
        let mut coder = Coder::new(self.at);
        // The row above.
        let mut above = [0; WIDTH as usize + 1];
        for y in 0..i32::from(self.h) {
            let (mut left, mut corner) = (0, 0);
            for x in 0..self.w {
                let column = usize::from(x);
                let up = above.get(column).copied().unwrap_or(0);
                let next = if x + 1 < self.w {
                    above.get(column + 1).copied().unwrap_or(0)
                } else {
                    0
                };
                let around = kind(left) << 6 | kind(up) << 4 | kind(corner) << 2 | kind(next);
                let v = if !coder.bit(around) {
                    0
                } else if coder.bit(256 + around) {
                    WHITE
                } else {
                    let slope = usize::from((left + up).saturating_sub(corner).min(15));
                    let mut node = 1;
                    for _ in 0..4 {
                        node = node * 2 + usize::from(coder.bit(512 + slope * 16 + node));
                    }
                    node as u8 & 15
                };
                if v != 0 {
                    f(x.into(), y, v);
                }
                if let Some(place) = above.get_mut(column) {
                    *place = v;
                }
                (left, corner) = (v, up);
            }
        }
    }
}

/// One glyph.
#[derive(Debug)]
pub struct Glyph {
    /// The character.
    pub ch: u16,
    /// Offset of the picture from the pen position.
    pub left: i8,
    /// Height of the top edge above the baseline.
    pub top: i8,
    /// Pen advance, whole pixels.
    pub adv: u8,
    /// Coverage.
    pub pixels: Pixels,
}

/// A prerendered font at one size; glyphs sorted by character.
#[derive(Debug)]
pub struct Font {
    /// The glyphs, sorted by `ch`.
    pub glyphs: &'static [Glyph],
}

impl Font {
    /// The glyph of `ch`, if generated.
    #[must_use]
    pub fn glyph(&self, ch: char) -> Option<&Glyph> {
        self.glyphs
            .binary_search_by(|g| u32::from(g.ch).cmp(&u32::from(ch)))
            .ok()
            .and_then(|i| self.glyphs.get(i))
    }

    /// Width of `s` with `tracking` extra pixels between characters. Missing characters count as
    /// nothing.
    #[must_use]
    pub fn measure(&self, s: &str, tracking: i32) -> i32 {
        let mut width = 0;
        for g in s.chars().filter_map(|c| self.glyph(c)) {
            width += i32::from(g.adv) + tracking;
        }
        if width == 0 { 0 } else { width - tracking }
    }

    /// Whether every character of `s` was generated.
    #[must_use]
    pub fn covers(&self, s: &str) -> bool {
        s.chars().all(|c| self.glyph(c).is_some())
    }
}

/// A prerendered picture with its place on the screen.
#[derive(Debug)]
pub struct Bitmap {
    /// Left edge.
    pub x: u8,
    /// Top edge.
    pub y: u8,
    /// Gray levels.
    pub pixels: Pixels,
}

/// Gray `v` (0–15) scaled by `level` (0–15), rounded.
#[must_use]
pub const fn scale(v: u8, level: u8) -> u8 {
    let v = if v > WHITE { WHITE } else { v };
    let l = if level > WHITE { WHITE } else { level };
    ((v as u16 * l as u16 + 7) / 15) as u8
}

/// Lighten the pixel at `(x, y)` to `gray`; outside the frame nothing happens.
pub fn lighten(fb: &mut Framebuffer, x: i32, y: i32, gray: u8) {
    if let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y)) {
        fb.lighten(x, y, gray);
    }
}

/// Overwrite the pixel at `(x, y)`; outside the frame nothing happens.
pub fn put(fb: &mut Framebuffer, x: i32, y: i32, gray: u8) {
    if let (Ok(px), Ok(py)) = (u16::try_from(x), u16::try_from(y)) {
        fb.set(px, py, gray);
    }
}

/// Take the share `v` of 15 away from the pixel at `(x, y)`.
pub fn darken(fb: &mut Framebuffer, x: i32, y: i32, v: u8) {
    if let (Ok(px), Ok(py)) = (u16::try_from(x), u16::try_from(y))
        && let Some(old) = fb.get(px, py)
    {
        fb.set(px, py, scale(old, WHITE - v.min(WHITE)));
    }
}

/// Draw a picture at its place, scaled by `level`.
pub fn bitmap(fb: &mut Framebuffer, bm: &Bitmap, level: u8) {
    bitmap_moved(fb, bm, 0, 0, level);
}

/// Draw a picture `(dx, dy)` away from its place.
pub fn bitmap_moved(fb: &mut Framebuffer, bm: &Bitmap, dx: i32, dy: i32, level: u8) {
    let (x0, y0) = (i32::from(bm.x) + dx, i32::from(bm.y) + dy);
    bm.pixels.each(|x, y, v| {
        lighten(fb, x0 + x, y0 + y, scale(v, level));
    });
}

/// Cut a picture out of what is there: white leaves black behind.
pub fn cut(fb: &mut Framebuffer, bm: &Bitmap) {
    let (x0, y0) = (i32::from(bm.x), i32::from(bm.y));
    bm.pixels.each(|x, y, v| darken(fb, x0 + x, y0 + y, v));
}

/// How a run of text is set.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Font.
    pub font: &'static Font,
    /// Gray level, 0–15.
    pub level: u8,
    /// Extra pixels between characters.
    pub tracking: i32,
}

impl Style {
    /// Untracked text.
    #[must_use]
    pub const fn new(font: &'static Font, level: u8) -> Self {
        Self {
            font,
            level,
            tracking: 0,
        }
    }

    /// The same with `tracking` pixels between characters.
    #[must_use]
    pub const fn tracked(self, tracking: i32) -> Self {
        Self { tracking, ..self }
    }
}

/// Draw `s` on the baseline `y` with the pen starting at `x`. Returns the pen position after the
/// last character.
pub fn text(fb: &mut Framebuffer, style: Style, x: i32, y: i32, s: &str) -> i32 {
    let mut pen = x;
    let mut drawn = false;
    for g in s.chars().filter_map(|c| style.font.glyph(c)) {
        let (x0, y0) = (pen + i32::from(g.left), y - i32::from(g.top));
        g.pixels.each(|x, y, v| {
            lighten(fb, x0 + x, y0 + y, scale(v, style.level));
        });
        pen += i32::from(g.adv) + style.tracking;
        drawn = true;
    }
    if drawn { pen - style.tracking } else { pen }
}

/// Draw `s` centred on `x`; half a pixel goes to the even side.
pub fn text_centred(fb: &mut Framebuffer, style: Style, x: i32, y: i32, s: &str) {
    let twice = 2 * x - style.font.measure(s, style.tracking);
    let left = twice.div_euclid(2);
    let left = if twice.rem_euclid(2) == 1 {
        left + (left & 1)
    } else {
        left
    };
    text(fb, style, left, y, s);
}

/// Draw `s` with its right edge at `x`.
pub fn text_right(fb: &mut Framebuffer, style: Style, x: i32, y: i32, s: &str) {
    let left = x - style.font.measure(s, style.tracking);
    text(fb, style, left, y, s);
}

/// Fill the rectangle with corners `(x0, y0)` and `(x1, y1)`, both inclusive.
pub fn fill(fb: &mut Framebuffer, x0: i32, y0: i32, x1: i32, y1: i32, gray: u8) {
    for y in y0.max(0)..=y1.min(i32::from(HEIGHT) - 1) {
        for x in x0.max(0)..=x1.min(i32::from(WIDTH) - 1) {
            put(fb, x, y, gray);
        }
    }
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
