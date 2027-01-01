//! Check command boundaries, board delays and the visible window.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]
use drv_ssd1327::{Brightness, Interface, Variant};
use embassy_futures::block_on;

#[derive(Default)]
struct Recorder {
    commands: Vec<Vec<u8>>,
    delays: Vec<(usize, u32)>,
}
impl Interface for Recorder {
    type Error = ();
    async fn command(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
        self.commands.push(bytes.to_vec());
        Ok(())
    }
    async fn data(&mut self, _: &[u8]) -> Result<(), Self::Error> {
        Err(())
    }
    async fn delay_ms(&mut self, ms: u32) {
        self.delays.push((self.commands.len(), ms));
    }
}

#[test]
fn each_panel_starts_in_its_own_order_and_with_its_own_pauses() {
    for model in [Variant::OffsetThenRemap, Variant::RemapThenOffset] {
        let mut bus = Recorder::default();
        block_on(model.initialize(&mut &mut bus)).unwrap();
        let mut expected: [&[u8]; 18] = [
            &[0xae],
            &[0x15, 0, 0x3f],
            &[0x75, 0, 0x5f],
            &[0x81, 0x80],
            &[0xa1, 0],
            &[0xa0, 0x42],
            &[0xa2, 0x60],
            &[0xa4],
            &[0xa8, 0x5f],
            &[0xab, 1],
            &[0xb1, 0xa2],
            &[0xb3, 0],
            &[0xb6, 4],
            &[0xbe, 5],
            &[0xd5, 0x62],
            &[
                0xb8, 0x02, 0x04, 0x07, 0x0b, 0x0f, 0x13, 0x17, 0x1c, 0x20, 0x25, 0x2a, 0x2f, 0x35,
                0x3a, 0x3f,
            ],
            &[0xaf],
            &[0xcb],
        ];
        if model == Variant::OffsetThenRemap {
            expected.swap(5, 6);
            assert_eq!(bus.delays, [(16, 10)]);
        } else {
            assert_eq!(bus.delays, [(16, 10), (18, 1)]);
        }
        assert_eq!(bus.commands, expected);
    }
}

#[test]
fn each_panel_has_its_own_contrast() {
    for (model, bright, dim) in [
        (Variant::OffsetThenRemap, 0xff, 0x40),
        (Variant::RemapThenOffset, 0x80, 0x10),
    ] {
        let mut bus = Recorder::default();
        for level in [Brightness::Bright, Brightness::Off, Brightness::Dim] {
            block_on(model.set_brightness(&mut bus, level)).unwrap();
        }
        let expected: &[&[u8]] = &[&[0xaf], &[0x81, bright], &[0xae], &[0xaf], &[0x81, dim]];
        assert_eq!(bus.commands, expected);
    }
}
