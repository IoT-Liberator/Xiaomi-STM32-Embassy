//! The progress ring of held gestures: a dim track and a bright arc from 12 o'clock,
//! clockwise, with round ends. Coverage and the angular span of every pixel come from build-time
//! tables, so filling needs only integer arithmetic.

use display_core::Framebuffer;

use crate::assets::{RING_BG, RING_CAPS, RING_DISCS, RING_PIXELS, RING_STEPS};
use crate::gfx::{coverage, lighten, put};

/// Sub-steps per step in the pixel table.
const SUB: u32 = 64;

/// Draw the ring filled to `steps` of [`RING_STEPS`] (clamped). The ring pixels are
/// overwritten, so the ring can be redrawn on the same frame as it fills.
pub fn draw(fb: &mut Framebuffer, steps: u16) {
    let steps = steps.min(RING_STEPS);
    let end = u32::from(steps) * SUB;
    for &(x, y, cov, lo, hi) in &RING_PIXELS {
        let (lo, hi) = (u32::from(lo), u32::from(hi));
        // Lit share of the pixel, as num / den.
        let (num, den) = if steps == 0 || end <= lo {
            (0, 1)
        } else if end >= hi || hi <= lo {
            (1, 1)
        } else {
            (end - lo, hi - lo)
        };
        let bg = u32::from(RING_BG);
        let v255 = u32::from(cov) * (bg * den + (255 - bg) * num) / (255 * den);
        put(fb, i32::from(x), i32::from(y), q4(v255));
    }
    if steps > 0 {
        cap(fb, 0);
        cap(fb, steps);
    }
}

/// 8-bit gray to 4 bits, rounded.
fn q4(v: u32) -> u8 {
    u8::try_from((v.min(255) * 15 + 127) / 255).unwrap_or(15)
}

/// Lighten the ring under a round end centred at table step `step`. The disc only lights
/// track pixels and never above the track's own coverage, so it rounds the end without
/// spilling past the soft edges of the track.
fn cap(fb: &mut Framebuffer, step: u16) {
    let Some(&(qx, qy)) = RING_CAPS.get(usize::from(step)) else {
        return;
    };
    let (ix, fx) = (i32::from(qx / 4), qx % 4);
    let (iy, fy) = (i32::from(qy / 4), qy % 4);
    let Some(disc) = RING_DISCS.get(usize::from(fy * 4 + fx)) else {
        return;
    };
    for row in 0..6u16 {
        for col in 0..6u16 {
            let c = coverage(disc, 6, col, row);
            let (x, y) = (ix - 3 + i32::from(col), iy - 3 + i32::from(row));
            if c != 0
                && let Some(track) = track_coverage(x, y)
            {
                lighten(fb, x, y, c.min(track));
            }
        }
    }
}

/// Coverage (0–15) of the track at `(x, y)`, if the pixel belongs to it.
fn track_coverage(x: i32, y: i32) -> Option<u8> {
    let (x, y) = (u8::try_from(x).ok()?, u8::try_from(y).ok()?);
    let i = RING_PIXELS
        .binary_search_by(|&(px, py, ..)| (py, px).cmp(&(y, x)))
        .ok()?;
    RING_PIXELS
        .get(i)
        .map(|&(_, _, cov, ..)| q4(u32::from(cov)))
}

/// Steps for `elapsed` of `total` (both in the same unit), clamped to a full ring.
#[must_use]
pub fn steps_for(elapsed: u32, total: u32) -> u16 {
    if total == 0 {
        return RING_STEPS;
    }
    let s = u64::from(elapsed.min(total)) * u64::from(RING_STEPS) / u64::from(total);
    u16::try_from(s).unwrap_or(RING_STEPS)
}
