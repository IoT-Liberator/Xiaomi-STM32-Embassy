//! The two pairing pages: the QR code, and the manual code in large digits. [`crate::Ui`] shows
//! them while a pairing window with a code is open.

use super::{block, level, picture};
use crate::assets as a;
use crate::fmt::mm_ss;
use crate::gfx::{Style, bitmap, invert, text_centred};
use crate::qr::Qr;
use display_core::{Framebuffer, WHITE};

/// The 11 digits of a manual code in the groups people read out: 4, 3 and 4.
fn groups(manual: &str) -> [&str; 3] {
    [manual.get(..4), manual.get(4..7), manual.get(7..11)].map(Option::unwrap_or_default)
}

/// Pairing page: the QR code on the left; the Matter mark, the 11-digit code and the time left on
/// the right. Dark on white, as phone cameras expect it, for the whole panel.
pub fn pairing(fb: &mut Framebuffer, qr: &Qr, manual: &str, secs_left: u32) {
    fb.clear(0);
    let scale = i32::from(qr.scale());
    let side = i32::from(qr.side()) * scale;
    let (x0, y0) = ((87 - side) / 2, (96 - side) / 2);
    for my in 0..qr.side() {
        for mx in 0..qr.side() {
            if qr.dark(mx, my) {
                let (x, y) = (x0 + i32::from(mx) * scale, y0 + i32::from(my) * scale);
                block(fb, x, y, scale, scale, WHITE);
            }
        }
    }
    bitmap(fb, &a::MATTER_QR, WHITE);
    if manual.len() == 11 {
        for (g, y) in groups(manual).into_iter().zip([43, 61, 79]) {
            text_centred(fb, Style::new(&a::CODE, WHITE), 107, y, g);
        }
    }
    let time = Style::new(&a::CODE_TIME, level::TIME);
    text_centred(fb, time, 107, 91, mm_ss(secs_left).as_str());
    invert(fb);
}

/// Second pairing page: the manual code in large digits, 4-3-4, or three rows of seven for the
/// 21-digit form. The Matter mark and the time left are on the left.
pub fn pairing_code(fb: &mut Framebuffer, manual: &str, secs_left: u32) {
    let left = mm_ss(secs_left);
    let long = manual.len() == 21;
    let (mark, x, y, time) = if long {
        (&a::MATTER_CODE_21, 16, 66, &a::UNIT)
    } else {
        (&a::MATTER_CODE, 20, 68, &a::LABEL)
    };
    picture(fb, mark);
    text_centred(fb, Style::new(time, level::HINT), x, y, left.as_str());
    let (rows, x, style) = if long {
        let row = |i: usize| manual.get(i * 7..i * 7 + 7).unwrap_or_default();
        let style = Style::new(&a::CODE_21, WHITE).tracked(-1);
        ([row(0), row(1), row(2)], 79, style)
    } else {
        (groups(manual), 82, Style::new(&a::CODE_BIG, WHITE))
    };
    for (row, y) in rows.into_iter().zip([29, 57, 85]) {
        text_centred(fb, style, x, y, row);
    }
}
