//! The commands of the 3H's panel, against a recording interface.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs
)]
use drv_ssd1327::*;
use embassy_futures::block_on;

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
fn the_3h_runs_the_fastest_scan_and_the_linear_table() {
    assert!(INIT.contains(&&[0xb3, 0xf0][..]));
    assert!(INIT.contains(&&[0xb9][..]));
}

#[test]
fn a_window_at_odd_pixels_is_sent_with_its_neighbours() {
    let mut panel = Ssd1327::new(Recorder::default());
    let mut frame = Framebuffer::new();
    for (y, row) in [(9, [1, 2, 3, 4]), (10, [5, 6, 7, 8])] {
        for (x, gray) in (4..).zip(row) {
            assert!(frame.set(x, y, gray));
        }
    }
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
