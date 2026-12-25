//! The pixels of all pictures and glyphs, written by `../ui-3h/assets/gen.py`, and the decoder.
//!
//! The stream comes from an arithmetic coder: LZMA's range coder with probabilities that do
//! not change, one byte each. A pixel is one bit for black, a second one for white and four of
//! gray. The pixels to its left and above choose the probabilities.
//!
//! A crate of its own because it runs for every pixel of every picture: it is built for speed
//! (`profile.release.package` in `mcu/Cargo.toml`), the rest of the program for size.
#![no_std]
#![forbid(unsafe_code)]

#[rustfmt::skip]
mod ink;
use ink::{INK, MODEL};

/// White, the highest gray.
const WHITE: u8 = 15;
/// The widest picture.
const WIDTH: usize = 128;

/// Call `f` with the column, row and gray (1 to 15) of every pixel that is not black, of the
/// picture that begins at `at`.
pub fn each(at: u16, width: u8, height: u8, f: &mut dyn FnMut(i32, i32, u8)) {
    let mut decoder = Decoder::new(at, width);
    for y in 0..i32::from(height) {
        let mut x = 0;
        for v in decoder.row() {
            if *v != 0 {
                f(x, y, *v);
            }
            x += 1;
        }
    }
}

/// One picture on its way out of the stream, row by row.
struct Decoder {
    data: &'static [u8],
    range: u32,
    code: u32,
    width: usize,
    row: [u8; WIDTH],
}

/// Four kinds of gray around a pixel: black, dark, light, white.
const KIND: [u8; 16] = [0, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 3];

#[inline(always)]
fn kind(v: u8) -> usize {
    KIND[usize::from(v & 15)].into()
}

/// The coder while a row is read: in registers, not in memory.
struct Bits {
    data: &'static [u8],
    range: u32,
    code: u32,
}

impl Bits {
    #[inline(always)]
    fn byte(&mut self) -> u32 {
        match self.data.split_first() {
            Some((first, rest)) => {
                self.data = rest;
                (*first).into()
            }
            None => 0,
        }
    }

    /// The next bit. Its probability is the `index`th.
    #[inline(always)]
    fn next(&mut self, index: usize) -> bool {
        // 768 of them: every index below is smaller.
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

impl Decoder {
    /// The picture that begins at `at` and is `width` pixels wide.
    fn new(at: u16, width: u8) -> Self {
        let mut bits = Bits {
            data: INK.get(usize::from(at)..).unwrap_or(&[]),
            range: u32::MAX,
            code: 0,
        };
        for _ in 0..4 {
            bits.code = bits.code << 8 | bits.byte();
        }
        Self {
            data: bits.data,
            range: bits.range,
            code: bits.code,
            width: usize::from(width).min(WIDTH),
            row: [0; WIDTH],
        }
    }

    /// The next row, one gray level (0 to 15) for each pixel.
    fn row(&mut self) -> &[u8] {
        let mut bits = Bits {
            data: self.data,
            range: self.range,
            code: self.code,
        };
        let row = self.row.get_mut(..self.width).unwrap_or(&mut []);
        // `row` holds the one above until a pixel is replaced. The kinds of the three pixels
        // around, moved on by one place for each step.
        let (mut left, mut corner) = (0u8, 0u8);
        let mut above = row.first().map_or(0, |v| kind(*v));
        let mut corner_kind = 0;
        for x in 0..row.len() {
            let next = row.get(x + 1).map_or(0, |v| kind(*v));
            let Some(place) = row.get_mut(x) else { break };
            let up = *place;
            let around = kind(left) << 6 | above << 4 | corner_kind << 2 | next;
            let v = if !bits.next(around) {
                0
            } else if bits.next(256 + around) {
                WHITE
            } else {
                let slope = (usize::from(left) + usize::from(up)).saturating_sub(corner.into());
                let tree = 512 + slope.min(15) * 16;
                let mut node = 1;
                for _ in 0..4 {
                    node = node * 2 + usize::from(bits.next(tree + node));
                }
                (node & 15) as u8
            };
            *place = v;
            (left, corner) = (v, up);
            (corner_kind, above) = (above, next);
        }
        (self.data, self.range, self.code) = (bits.data, bits.range, bits.code);
        self.row.get(..self.width).unwrap_or(&[])
    }
}
