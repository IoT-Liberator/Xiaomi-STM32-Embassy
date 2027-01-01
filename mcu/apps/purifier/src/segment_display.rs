//! Layout of the observed digit RAM. Controller part numbers and the
//! meaning of unidentified annunciators are deliberately left open.
use super::{Appliance, Mode, Numeric};
const GLYPHS: [u8; 10] = [0x3f, 6, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 7, 0x7f, 0x6f];

/// Frame supplied to a two-wire or three-wire segment driver.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SegmentDisplay {
    /// Segment and indicator positions in display RAM.
    pub ram: [u8; 14],
    /// Power to the display controller.
    pub on: bool,
    /// Three-bit intensity.
    pub level: u8,
}

fn digits(mut number: u16, out: &mut [u8]) {
    for digit in out.iter_mut().rev() {
        *digit = GLYPHS[usize::from(number % 10)];
        number /= 10;
    }
}

impl Appliance<Numeric> {
    /// Render only available values. On 4 Lite the first mode tap while
    /// blank wakes the display without changing stored brightness.
    pub fn display(&self) -> Option<SegmentDisplay> {
        let s = self.settings();
        let three_wire = self.io.board().display_bus()?.strobe.is_some();
        let mut frame = SegmentDisplay {
            ram: [0; 14],
            on: three_wire,
            level: 0,
        };
        // The panel has no Matter sign. Three dashes cannot be confused
        // with a measurement and leave the unknown indicators untouched.
        if !self.io.motor.open
            && !self.io.motor.stalled
            && let Some(lit) = self.io.panel.identify.phase(self.io.telemetry.now_ms)
        {
            if lit {
                frame.on = true;
                frame.level = if three_wire { 3 } else { 7 };
                if three_wire {
                    for digit in [8, 10, 12] {
                        frame.ram[digit] = 0x40;
                    }
                } else {
                    frame.ram[12] = 7;
                }
            }
            return Some(frame);
        }
        if !s.power
            || !self.io.panel.display_enabled
            || (s.brightness == 0 && !self.io.panel.wake_display)
        {
            return Some(frame);
        }
        frame.on = true;
        let mut masks = [0; 7];
        if let Some((_, pm)) = self.io.sensors.pm {
            digits(pm.min(999), &mut masks[..3]);
        }
        if three_wire {
            frame.level = if s.brightness == 2 { 3 } else { 1 };
            if let Some((temp, rh)) = self.io.sensors.climate {
                // The digit controller converts whole °C with truncation.
                // Leave out-of-range values blank instead of dropping hundreds.
                let degrees = if self.io.panel.temperature_unit == 2 {
                    i32::from(temp) * 9 / 5 + 32
                } else {
                    i32::from(temp)
                };
                if (0..100).contains(&degrees) {
                    digits(degrees as u16, &mut masks[3..5]);
                }
                digits(u16::from(rh.min(99)), &mut masks[5..]);
            }
            for (i, mask) in masks.into_iter().enumerate() {
                frame.ram[12 - 2 * i] = mask;
            }
            match s.mode {
                Mode::Auto => frame.ram[12] |= 0x80,
                Mode::Sleep => frame.ram[13] |= 1,
                Mode::Favorite => frame.ram[10] |= 0x80,
                Mode::Manual => {}
            }
        } else {
            frame.level = s.brightness.saturating_sub(1);
            for (digit, mask) in masks[..3].iter().enumerate() {
                for bit in 0..7 {
                    frame.ram[2 * bit] |= ((mask >> bit) & 1) << digit;
                }
            }
            let at = match s.mode {
                Mode::Auto => 6,
                Mode::Sleep => 8,
                Mode::Favorite => 10,
                Mode::Manual => return Some(frame),
            };
            frame.ram[at] |= 8;
            if self.io.telemetry.cloud {
                frame.ram[12] |= 8;
            }
        }
        Some(frame)
    }
}
