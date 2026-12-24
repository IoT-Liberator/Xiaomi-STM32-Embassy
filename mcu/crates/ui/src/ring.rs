//! Rings and their round ends, antialiased in integer arithmetic: the filling ring of a held
//! gesture, the emptying one of a confirmation and the turning one of the boot logo.

use display_core::{Framebuffer, WHITE};

use crate::assets::SINE;
use crate::gfx::{darken, lighten, scale};

/// Steps of a full turn.
pub const STEPS: u16 = 512;
/// Sub-pixels in one pixel.
const SUB: i32 = 16;
/// Gray of the part not filled yet.
const TRACK: u8 = 4;

/// A ring: centre on a pixel corner, outer radius and width in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
    /// Centre.
    pub x: i32,
    /// Centre.
    pub y: i32,
    /// Outer radius.
    pub radius: i32,
    /// Width.
    pub width: i32,
}

/// `SINE` at `step`, for a turn of [`STEPS`] clockwise from 12 o'clock.
fn sine(step: i32) -> i32 {
    let step = step.rem_euclid(512);
    let (half, step) = (step / 256, step % 256);
    let i = if step > 128 { 256 - step } else { step };
    let v = usize::try_from(i)
        .ok()
        .and_then(|i| SINE.get(i))
        .map_or(0, |&v| i32::from(v));
    if half == 1 { -v } else { v }
}

/// Unit vector (scaled by 16384) towards `step`; y grows downwards.
fn direction(step: i32) -> (i32, i32) {
    (sine(step), -sine(step + 128))
}

fn distance(dx: i32, dy: i32) -> i32 {
    let square = (dx * dx + dy * dy).unsigned_abs();
    i32::try_from(square.isqrt()).unwrap_or(i32::MAX)
}

/// Gray 0–15 of a pixel whose centre lies `inside` sub-pixels within an edge.
fn edge(inside: i32) -> u8 {
    let share = (inside + SUB / 2).clamp(0, SUB);
    u8::try_from((share * 15 + SUB / 2) / SUB).unwrap_or(WHITE)
}

impl Ring {
    /// Visit the pixels the ring touches with the offset of their centre from its own, in
    /// sub-pixels.
    fn each(self, mut f: impl FnMut(i32, i32, i32, i32)) {
        let outer = self.radius * SUB + SUB;
        let inner = ((self.radius - self.width) * SUB - SUB).max(0);
        for y in -self.radius - 1..=self.radius {
            for x in -self.radius - 1..=self.radius {
                let (dx, dy) = (x * SUB + SUB / 2, y * SUB + SUB / 2);
                // Most of the square is passed over without a square root.
                if (inner * inner..=outer * outer).contains(&(dx * dx + dy * dy)) {
                    f(self.x + x, self.y + y, dx, dy);
                }
            }
        }
    }

    /// Coverage of the whole ring at an offset.
    fn track(self, dx: i32, dy: i32) -> u8 {
        let d = distance(dx, dy);
        edge((self.radius * SUB - d).min(d - (self.radius - self.width) * SUB))
    }

    /// Coverage of the round end at `step`.
    fn end(self, step: i32, dx: i32, dy: i32) -> u8 {
        let middle = (2 * self.radius - self.width) * SUB / 2;
        let (ux, uy) = direction(step);
        let (cx, cy) = (middle * ux / 16384, middle * uy / 16384);
        edge(self.width * SUB / 2 - distance(dx - cx, dy - cy))
    }

    /// Whether an offset lies in the first `steps` of the turn.
    fn within(steps: i32, dx: i32, dy: i32) -> bool {
        let (ux, uy) = direction(steps);
        // Clockwise of the start, and not yet past the end.
        let after_start = dx >= 0;
        let before_end = dx * uy - dy * ux >= 0;
        if steps <= 256 {
            after_start && before_end
        } else {
            after_start || before_end
        }
    }

    /// Draw the ring with the first `steps` of [`STEPS`] lit, round at both ends.
    pub fn draw(self, fb: &mut Framebuffer, steps: u16) {
        let steps = i32::from(steps.min(STEPS));
        self.each(|x, y, dx, dy| {
            let track = self.track(dx, dy);
            if track == 0 {
                return;
            }
            let lit = if steps == 0 {
                0
            } else if steps >= i32::from(STEPS) || Self::within(steps, dx, dy) {
                track
            } else {
                self.end(0, dx, dy).max(self.end(steps, dx, dy)).min(track)
            };
            lighten(fb, x, y, lit.max(scale(track, TRACK)));
        });
    }

    /// Clear a disc of the outer radius and `margin` half pixels more.
    pub fn clear(self, fb: &mut Framebuffer, margin: i32) {
        let grown = Self {
            radius: self.radius + margin / 2 + 1,
            width: self.radius + margin / 2 + 1,
            ..self
        };
        let radius = self.radius * SUB + margin * SUB / 2;
        grown.each(|x, y, dx, dy| darken(fb, x, y, edge(radius - distance(dx, dy))));
    }

    /// The open ring of the boot logo with its bright end at `head`, fading towards its tail and
    /// scaled by `level`.
    pub fn boot(self, fb: &mut Framebuffer, head: u16, level: u8) {
        /// Lit part of the turn, 320 degrees.
        const SPAN: i32 = 455;
        const TAIL: i32 = 6;
        let head = i32::from(head);
        self.each(|x, y, dx, dy| {
            let track = self.track(dx, dy);
            if track == 0 {
                return;
            }
            let behind = (head - angle(dx, dy)).rem_euclid(512);
            let (cover, gray) = if behind <= SPAN {
                (track, 15 - ((15 - TAIL) * behind + SPAN / 2) / SPAN)
            } else {
                let (front, back) = (self.end(head, dx, dy), self.end(head - SPAN, dx, dy));
                if front >= back {
                    (front.min(track), 15)
                } else {
                    (back.min(track), TAIL)
                }
            };
            let gray = u8::try_from(gray).unwrap_or(WHITE);
            lighten(fb, x, y, scale(scale(cover, gray), level));
        });
    }
}

/// Step of the turn an offset points to, within a step or two.
fn angle(dx: i32, dy: i32) -> i32 {
    let (ax, ay) = (dx.abs(), dy.abs());
    let (small, large) = (ax.min(ay), ax.max(ay).max(1));
    // atan(t) in steps, for t in 0..=1 scaled by 256: 64 t + 22 t (1 - t).
    let t = small * 256 / large;
    let octant = (64 * t * 256 + 22 * t * (256 - t)) / 65536;
    let from_vertical = if ax <= ay { octant } else { 128 - octant };
    match (dx >= 0, dy < 0) {
        (true, true) => from_vertical,
        (true, false) => 256 - from_vertical,
        (false, false) => 256 + from_vertical,
        (false, true) => 512 - from_vertical,
    }
}

/// Steps for `elapsed` of `total` (both in the same unit), clamped to a full turn.
#[must_use]
pub fn steps_for(elapsed: u32, total: u32) -> u16 {
    if total == 0 {
        return STEPS;
    }
    let s = u64::from(elapsed.min(total)) * u64::from(STEPS) / u64::from(total);
    u16::try_from(s).unwrap_or(STEPS)
}
