//! Serialize a completed 14-byte image, independent of digit placement. The
//! two-wire bus shifts MSB first with a ninth clock. The three-wire bus uses
//! an active-low strobe, LSB first and explicit byte addresses.
use super::registers::{TICKS_PER_SECOND, output};
use purifier::SegmentDisplay as Display;
use purifier_boards::PanelBus;

/// The panel samples the latest display state at 20 Hz. TIM6 paces
/// refreshes. The bit edges within a byte are GPIO instruction paced.
/// Neither panel has a measured electrical edge limit.
pub const REFRESH_TICKS: u64 = TICKS_PER_SECOND as u64 / 20;

/// At 115200 baud the radio has only 87 µs between bytes. Shift one panel
/// byte per pass, allowing RX, contact and tachometer checks between bytes.
#[derive(Default)]
pub struct Transfer {
    frame: Option<Display>,
    index: u8,
}

impl Transfer {
    pub fn refresh(&mut self, frame: Display) {
        if self.index == 0 && self.frame != Some(frame) {
            self.frame = Some(frame);
            self.index = 1;
        }
    }

    pub fn step(&mut self, bus: PanelBus) {
        let Some(frame) = self.frame.as_ref().filter(|_| self.index != 0) else {
            return;
        };
        let strobe = bus.strobe.is_some();
        let end = if strobe { 30 } else { 17 };
        let i = self.index;
        let (byte, first, last) = if i == 1 {
            (if strobe { 0x44 } else { 0x40 }, true, true)
        } else if i == end {
            (0x80 | (u8::from(frame.on) << 3) | frame.level, true, true)
        } else if strobe {
            let address = (i - 2) / 2;
            if i.is_multiple_of(2) {
                (0xc0 + address, true, false)
            } else {
                (frame.ram[usize::from(address)], false, true)
            }
        } else if i == 2 {
            (0xc0, true, false)
        } else {
            (frame.ram[usize::from(i - 3)], false, i == end - 1)
        };
        if first {
            output(bus.clock, true);
            output(bus.data, true);
            output(bus.strobe.unwrap_or(bus.data), false);
        }
        for bit in 0..8 {
            output(bus.clock, false);
            let shift = if strobe { bit } else { 7 - bit };
            output(bus.data, byte & (1 << shift) != 0);
            output(bus.clock, true);
        }
        if !strobe {
            output(bus.clock, false);
            output(bus.data, false);
            output(bus.clock, true);
        }
        if last {
            output(bus.strobe.unwrap_or(bus.data), true);
        }
        self.index = if i == end { 0 } else { i + 1 };
    }
}
