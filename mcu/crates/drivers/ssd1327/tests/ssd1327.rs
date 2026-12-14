//! Driver and frame tests against a recording interface.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]
use drv_ssd1327::*;
use embassy_futures::block_on;
use proptest::prelude::*;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Xfer {
    Cmd(Vec<u8>),
    Data(Vec<u8>),
}

#[derive(Default)]
struct Recorder {
    log: Vec<Xfer>,
    fail_after: Option<usize>,
}

impl Interface for Recorder {
    type Error = ();
    async fn command(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.push(Xfer::Cmd(bytes.to_vec()))
    }
    async fn data(&mut self, bytes: &[u8]) -> Result<(), ()> {
        self.push(Xfer::Data(bytes.to_vec()))
    }
}

impl Recorder {
    fn push(&mut self, x: Xfer) -> Result<(), ()> {
        if self.fail_after.is_some_and(|n| self.log.len() >= n) {
            return Err(());
        }
        self.log.push(x);
        Ok(())
    }
}

#[test]
fn init_sends_the_sequence_then_a_black_frame_with_the_display_off() {
    let mut panel = Ssd1327::new(Recorder::default());
    block_on(panel.init()).unwrap();
    let log = &panel.interface().log;
    let expected: Vec<Xfer> = INIT
        .iter()
        .map(|c| Xfer::Cmd(c.to_vec()))
        .chain([
            Xfer::Cmd(vec![0x15, 0x00, 0x3F]),
            Xfer::Cmd(vec![0x75, 0x00, 0x5F]),
        ])
        .chain((0..HEIGHT).map(|_| Xfer::Data(vec![0; ROW_BYTES])))
        .collect();
    assert_eq!(*log, expected);
    assert_eq!(log[0], Xfer::Cmd(vec![0xAE]), "starts with the display off");
    assert!(
        !log.contains(&Xfer::Cmd(vec![0xAF])),
        "init never switches it on"
    );
    assert_eq!(panel.brightness(), None);
}

#[test]
fn flush_sends_the_window_then_the_frame() {
    let mut panel = Ssd1327::new(Recorder::default());
    let mut frame = Framebuffer::new();
    frame.set(5, 7, 9);
    block_on(panel.flush(&frame)).unwrap();
    assert_eq!(
        panel.interface().log,
        vec![
            Xfer::Cmd(vec![0x15, 0x00, 0x3F]),
            Xfer::Cmd(vec![0x75, 0x00, 0x5F]),
            Xfer::Data(frame.bytes().to_vec()),
        ]
    );
}

#[test]
fn every_init_command_has_the_parameters_the_controller_expects() {
    for command in INIT {
        let params = match command[0] {
            0x15 | 0x75 => 2,
            0x81 | 0xA0 | 0xA1 | 0xA2 | 0xA8 | 0xAB | 0xB1 | 0xB3 | 0xB6 | 0xBE | 0xD5 => 1,
            0xAE | 0xAF | 0xA4 | 0xB9 => 0,
            other => panic!("unexpected command {other:#04x}"),
        };
        assert_eq!(command.len(), 1 + params, "{command:02x?}");
    }
}

#[test]
fn brightness_switches_contrast_and_power_and_skips_repeats() {
    let mut panel = Ssd1327::new(Recorder::default());
    block_on(panel.set_brightness(Brightness::Bright)).unwrap();
    block_on(panel.set_brightness(Brightness::Bright)).unwrap();
    block_on(panel.set_brightness(Brightness::Dim)).unwrap();
    block_on(panel.set_brightness(Brightness::Off)).unwrap();
    assert_eq!(
        panel.interface().log,
        vec![
            Xfer::Cmd(vec![0x81, 0x80]),
            Xfer::Cmd(vec![0xAF]),
            Xfer::Cmd(vec![0x81, 0x10]),
            Xfer::Cmd(vec![0xAF]),
            Xfer::Cmd(vec![0xAE]),
        ]
    );
    assert_eq!(panel.brightness(), Some(Brightness::Off));
}

#[test]
fn a_failed_transfer_forgets_the_brightness_so_the_next_call_resends() {
    let mut panel = Ssd1327::new(Recorder {
        log: vec![],
        fail_after: Some(1),
    });
    assert!(block_on(panel.set_brightness(Brightness::Bright)).is_err());
    assert_eq!(panel.brightness(), None);
    let mut panel = Ssd1327::new(Recorder::default());
    block_on(panel.set_brightness(Brightness::Bright)).unwrap();
    block_on(panel.init()).unwrap();
    assert_eq!(panel.brightness(), None, "init leaves the display off");
}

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
fn fill_and_blit_clip_to_the_frame() {
    let mut frame = Framebuffer::new();
    frame.fill_rect(120, 90, 20, 20, 7);
    assert_eq!(frame.get(127, 95), Some(7));
    assert_eq!(frame.get(119, 95), Some(0));
    frame.clear(0);
    // 3×2 pixmap: rows of two bytes.
    let pixmap = [0x12, 0x30, 0x45, 0x60];
    assert!(frame.blit(126, 94, 3, 2, &pixmap));
    assert_eq!(frame.get(126, 94), Some(1));
    assert_eq!(frame.get(127, 94), Some(2));
    assert_eq!(frame.get(126, 95), Some(4));
    assert_eq!(frame.get(127, 95), Some(5));
    assert!(!frame.blit(0, 0, 3, 3, &pixmap), "short pixmap");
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

#[test]
fn three_h_clock_and_linear_grayscale_are_preserved() {
    assert!(INIT.contains(&&[0xb3, 0xf0][..]));
    assert!(INIT.contains(&&[0xb9][..]));
}

#[test]
fn odd_bounds_include_neighbors_without_the_intervening_row_gaps() {
    let mut panel = Ssd1327::new(Recorder::default());
    let mut frame = Framebuffer::new();
    assert!(frame.blit(4, 9, 4, 2, &[0x12, 0x34, 0x56, 0x78]));
    let area = Window::from_pixels(5, 9, 2, 2).unwrap();
    block_on(panel.flush_window(&frame, area)).unwrap();
    assert_eq!(
        panel.interface().log,
        [
            Xfer::Cmd(vec![0x15, 2, 3]),
            Xfer::Cmd(vec![0x75, 9, 10]),
            Xfer::Data(vec![0x12, 0x34]),
            Xfer::Data(vec![0x56, 0x78]),
        ]
    );
}
