//! The panel receives command and data transfers separately.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use display_core::{Brightness, Framebuffer, Interface, Panel, Window};
use drv_ssd1320::Ssd1320;
use embassy_futures::block_on;

#[derive(Default)]
struct Bus {
    commands: Vec<Vec<u8>>,
    // The number of commands before a data transfer records its ordering.
    data: Vec<(usize, Vec<u8>)>,
    fail_command: Option<usize>,
}

impl Interface for Bus {
    type Error = ();
    async fn command(&mut self, bytes: &[u8]) -> Result<(), ()> {
        if self.fail_command == Some(self.commands.len()) {
            self.fail_command = None;
            return Err(());
        }
        self.commands.push(bytes.to_vec());
        Ok(())
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.data.push((self.commands.len(), bytes.to_vec()));
        Ok(())
    }
}

#[test]
fn init_clears_the_visible_area_before_switching_on() {
    let mut panel = Ssd1320::new(Bus::default());
    let mut frame = Framebuffer::new();
    frame.clear(15);
    block_on(panel.initialize(&mut frame)).unwrap();
    let commands: &[&[u8]] = &[
        &[0xfd, 0x12],
        &[0xae],
        &[0x20, 0],
        &[0x21, 0x10, 0x4f],
        &[0x22, 0, 0x5f],
        &[0x25, 0],
        &[0xa1],
        &[0xa2, 0],
        &[0xa4],
        &[0xa6],
        &[0xa8, 0x5f],
        &[0xad, 0x10],
        &[0x81, 0xaf],
        &[0xbc, 0x1e],
        &[0xc0],
        &[0xd3, 0x80],
        &[0xd5, 0x11],
        &[0xd9, 0x72],
        &[0xda, 0x32],
        &[0xdb, 0x20],
        &[0xbf],
        &[0x21, 0x10, 0x4f],
        &[0x22, 0, 0x5f],
        &[0xaf],
    ];
    assert_eq!(panel.interface().commands, commands);
    assert_eq!(panel.interface().data, [(23, vec![0; 6144])]);
    assert_eq!(panel.brightness(), None);
}

#[test]
fn the_left_pixel_goes_out_in_the_high_half_of_a_byte() {
    let mut panel = Ssd1320::new(Bus::default());
    let mut frame = Framebuffer::new();
    frame.set(0, 0, 12);
    frame.set(1, 0, 3);
    frame.set(127, 95, 10);
    block_on(panel.flush(&frame)).unwrap();
    let mut expected = vec![0; 6144];
    expected[0] = 0xc3;
    expected[6143] = 0x0a;
    assert_eq!(panel.interface().commands, [[0x21, 16, 79], [0x22, 0, 95]]);
    assert_eq!(panel.interface().data, [(2, expected)]);
}

#[test]
fn a_window_at_odd_pixels_is_sent_with_its_neighbours() {
    let mut panel = Ssd1320::new(Bus::default());
    let mut frame = Framebuffer::new();
    for (y, row) in [(94, [1, 2, 3, 4]), (95, [5, 6, 7, 8])] {
        for (x, gray) in (124..).zip(row) {
            assert!(frame.set(x, y, gray));
        }
    }
    let area = Window::from_pixels(125, 94, 2, 2).unwrap();
    block_on(Panel::flush_window(&mut panel, &frame, area)).unwrap();
    assert_eq!(panel.interface().commands, [[0x21, 78, 79], [0x22, 94, 95]]);
    assert_eq!(
        panel.interface().data,
        [(2, vec![0x12, 0x34]), (2, vec![0x56, 0x78])]
    );
}

#[test]
fn a_brightness_is_sent_once_with_the_contrast_of_this_panel() {
    let mut panel = Ssd1320::new(Bus::default());
    for level in [
        Brightness::Bright,
        Brightness::Bright,
        Brightness::Dim,
        Brightness::Off,
        Brightness::Off,
    ] {
        block_on(Panel::set_brightness(&mut panel, level)).unwrap();
        assert_eq!(panel.brightness(), Some(level));
    }
    let expected: &[&[u8]] = &[
        &[0xaf],
        &[0x81, 0xff],
        &[0xa4],
        &[0xaf],
        &[0x81, 0x50],
        &[0xa4],
        &[0xae],
    ];
    assert_eq!(panel.interface().commands, expected);
}

#[test]
fn a_failed_brightness_change_is_sent_again() {
    let mut panel = Ssd1320::new(Bus {
        fail_command: Some(2),
        ..Bus::default()
    });
    block_on(panel.set_brightness(Brightness::Off)).unwrap();
    assert!(block_on(panel.set_brightness(Brightness::Dim)).is_err());
    assert_eq!(panel.brightness(), None);
    block_on(panel.set_brightness(Brightness::Off)).unwrap();
    assert_eq!(panel.interface().commands, [[0xae], [0xaf], [0xae]]);
}
