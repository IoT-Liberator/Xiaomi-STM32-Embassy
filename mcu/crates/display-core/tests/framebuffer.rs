//! Pixels of the frame in memory, two to a byte.
#![allow(clippy::indexing_slicing)]
use display_core::{FRAME_BYTES, Framebuffer, HEIGHT, WIDTH};
use proptest::prelude::*;

#[test]
fn the_left_pixel_is_the_high_nibble() {
    let mut frame = Framebuffer::new();
    assert!(frame.set(0, 0, 0xA));
    assert!(frame.set(1, 0, 0x3));
    assert!(frame.set(127, 95, 0xF));
    assert_eq!(frame.bytes()[0], 0xA3);
    assert_eq!(frame.bytes()[FRAME_BYTES - 1], 0x0F);
    assert!(!frame.set(128, 0, 1));
    assert!(!frame.set(0, 96, 1));
    assert_eq!(frame.get(128, 0), None);
    frame.set(2, 0, 99);
    assert_eq!(frame.get(2, 0), Some(15), "gray is clamped");
}

#[test]
fn clear_fills_the_frame_and_clamps_the_gray() {
    let mut frame = Framebuffer::new();
    frame.clear(20);
    assert!(frame.bytes().iter().all(|b| *b == 0xFF));
}

proptest! {
    #[test]
    fn set_then_get_round_trips_and_touches_one_pixel(
        x in 0u16..WIDTH, y in 0u16..HEIGHT, gray in 0u8..16, fill in 0u8..16
    ) {
        let mut frame = Framebuffer::new();
        frame.clear(fill);
        frame.set(x, y, gray);
        for py in 0..HEIGHT {
            for px in 0..WIDTH {
                let want = if (px, py) == (x, y) { gray } else { fill };
                prop_assert_eq!(frame.get(px, py), Some(want));
            }
        }
    }
}
