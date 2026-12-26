//! Geometry and segmented transfer tests, independent of controller addressing.
#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
use display_core::{Framebuffer, Interface, Window};
use embassy_futures::block_on;
use proptest::prelude::*;

#[derive(Default)]
struct Rows(Vec<Vec<u8>>);

impl Interface for Rows {
    type Error = ();
    async fn command(&mut self, _: &[u8]) -> Result<(), ()> {
        Err(())
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.0.push(bytes.to_vec());
        Ok(())
    }
}

#[test]
fn a_band_of_full_width_is_one_transfer() {
    let mut fb = Framebuffer::new();
    for y in 8..16 {
        for x in 0..128 {
            fb.set(x, y, 10);
        }
    }
    let mut rows = Rows::default();
    let area = Window::from_pixels(0, 8, 128, 8).unwrap();
    block_on(area.write(&mut rows, &fb)).unwrap();
    assert_eq!(rows.0, [vec![0xaa; 512]]);
}

#[test]
fn a_window_without_size_or_outside_is_refused() {
    for (x, y, w, h) in [(0, 0, 0, 1), (0, 0, 1, 0), (128, 95, 1, 1), (127, 96, 1, 1)] {
        assert_eq!(Window::from_pixels(x, y, w, h), None);
    }
}

#[test]
fn a_window_is_cut_at_the_edge() {
    let corner = Window::from_pixels(127, 95, u16::MAX, u16::MAX).unwrap();
    assert_eq!(corner.columns(), [63, 63]);
    assert_eq!(corner.rows(), [95, 95]);
}

proptest! {
    #[test]
    fn all_pixels_and_only_their_paired_neighbors_are_sent(
        x in 0..128u16, y in 0..96u16, w in 1..160u16, h in 1..128u16
    ) {
        let area = Window::from_pixels(x,y,w,h).unwrap();
        let mut frame=Framebuffer::new();
        let mut expected = Vec::new();
        for row in y..(y+h).min(96) {
            for pair in x/2..(x+w).min(128).div_ceil(2) {
                let left = u8::try_from(row % 16).unwrap();
                let right = u8::try_from(pair % 16).unwrap();
                expected.push((left<<4) | right);
                frame.set(pair*2,row,left);
                frame.set(pair*2+1,row,right);
            }
        }
        let mut rows=Rows::default();
        block_on(area.write(&mut rows, &frame)).unwrap();
        prop_assert_eq!(rows.0.concat(),expected);
    }
}
