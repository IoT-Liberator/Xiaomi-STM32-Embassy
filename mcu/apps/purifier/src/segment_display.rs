//! Project local readings into the product's digit and symbol map.
//! The GPIO serializer in runtime/cooperative/display.rs only sees the result.
use super::{Appliance, Mode, Numeric};
use purifier_profiles::segments::{Blanking, ParticleDigits, Symbol};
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

impl SegmentDisplay {
    // Static offsets let the ARM optimizer lower each fitted map to direct stores.
    #[inline(always)]
    fn particles(&mut self, layout: ParticleDigits, masks: &[u8; 3]) {
        match layout {
            ParticleDigits::Bytes([a, b, c]) => {
                self.ram[usize::from(a)] = masks[0];
                self.ram[usize::from(b)] = masks[1];
                self.ram[usize::from(c)] = masks[2];
            }
            ParticleDigits::EvenColumns => {
                for (digit, mask) in masks.iter().enumerate() {
                    for bit in 0..7 {
                        self.ram[2 * bit] |= ((mask >> bit) & 1) << digit;
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn pair(&mut self, offsets: [u8; 2], value: u16) {
        let mut masks = [0; 2];
        digits(value, &mut masks);
        self.ram[usize::from(offsets[0])] = masks[0];
        self.ram[usize::from(offsets[1])] = masks[1];
    }

    fn illuminate(&mut self, symbol: Symbol) {
        self.ram[usize::from(symbol.byte)] |= symbol.mask;
    }
}
impl Appliance<Numeric> {
    /// Identify uses only the PM digits. An interlock or fault suppresses it.
    pub fn display(&self) -> Option<SegmentDisplay> {
        let panel = self.io.board().panel?;
        let map = panel.map;
        let mut frame = SegmentDisplay {
            ram: [0; 14],
            on: panel.blanking == Blanking::Clear,
            level: 0,
        };
        let s = self.settings();
        let identify = if self.io.motor.open || self.io.motor.stalled {
            None
        } else {
            self.io.panel.identify.phase(self.io.telemetry.now_ms)
        };
        let mut masks = [0; 3];
        let level = match identify {
            Some(false) => return Some(frame),
            Some(true) => {
                masks = [0x40; 3];
                panel.intensity.maximum()
            }
            None => {
                if !s.power
                    || !self.io.panel.display_enabled
                    || (s.brightness == 0 && !self.io.panel.wake_display)
                {
                    return Some(frame);
                }
                if let Some((_, pm)) = self.io.sensors.pm {
                    digits(pm.min(999), &mut masks);
                }
                s.brightness
            }
        };
        frame.on = true;
        frame.level = panel.intensity.code(level);
        frame.particles(map.particles, &masks);
        if identify.is_some() {
            return Some(frame);
        }
        if let Some(fields) = map.climate
            && let Some((temp, rh)) = self.io.sensors.climate
        {
            // Conversion starts from whole °C. Leave out-of-range values blank.
            let degrees = if self.io.panel.temperature_unit == 2 {
                i32::from(temp) * 9 / 5 + 32
            } else {
                i32::from(temp)
            };
            if (0..100).contains(&degrees) {
                frame.pair(fields.temperature, degrees as u16);
            }
            frame.pair(fields.humidity, u16::from(rh.min(99)));
        }
        match s.mode {
            Mode::Auto => frame.illuminate(map.auto),
            Mode::Sleep => frame.illuminate(map.sleep),
            Mode::Favorite => frame.illuminate(map.favorite),
            Mode::Manual => {}
        }
        if self.io.telemetry.cloud
            && let Some(cloud) = map.cloud
        {
            frame.illuminate(cloud);
        }
        Some(frame)
    }
}
