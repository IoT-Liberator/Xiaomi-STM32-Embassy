//! Interpret complete PM frames without changing how app-3h calibrates H42.
use super::Model;
use drv_pms::{Kind, Parser};
use purifier_sensors::pm::CoarseIndex;

/// One valid received frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Profile-adjusted PM2.5.
    pub pm25: u16,
    /// Unitless coarse-particle index, only when present and usable.
    pub coarse: Option<CoarseIndex>,
}

/// Original 4/4 Pro H42 parser, before downstream display limits.
/// The three exact-boundary results reflect floating-point truncation in
/// the original double-precision calculation. All other inputs in 2..999
/// match the rational curve exactly. Keep the discontinuity at 1000.
#[must_use]
pub const fn stock_h42(raw: u16) -> u16 {
    match raw {
        0 | 1 => 0,
        1000.. => 999,
        40 => 24,
        496 => 399,
        800 => 799,
        _ => {
            let x = raw as u32;
            (3800 * x / (6200 - 3 * x)) as u16
        }
    }
}

/// Byte stream shared by the four board profiles. The task timestamps each
/// returned sample and lets its previous reading expire after invalid frames.
pub struct Particles {
    model: Model,
    parser: Parser,
    nonzero: u32,
    last: Option<Kind>,
    held: u8,
    remaining: u8,
}
impl Particles {
    /// Begin autodetection on 4/4 Pro, or wait for H44 on Elite and Smartmi.
    #[must_use]
    pub const fn new(model: Model) -> Self {
        Self {
            model,
            parser: Parser::new(),
            nonzero: 0,
            last: None,
            held: 1,
            remaining: 0,
        }
    }

    /// The original Elite firmware sometimes substitutes a small held
    /// reading when the raw field is exactly one. A caller may supply that
    /// state for replay. Without a hold we report the measured one directly.
    pub fn hold_minimum(&mut self, level: u8, count: u8) {
        self.held = level.max(1);
        self.remaining = count;
    }

    /// Discard partial UART data after a receive error.
    pub fn reset(&mut self) {
        self.parser.reset();
        self.nonzero = 0;
    }

    /// Consume one byte. Malformed lengths and bad sums never refresh a sample.
    pub fn push(&mut self, byte: u8) -> Option<Sample> {
        // The common 3H parser checks only the low length byte. Track the high
        // byte (position 2 of 32) without buffering the frame a second time.
        self.nonzero = (self.nonzero << 1) | u32::from(byte != 0);
        let frame = self.parser.push(byte)?;
        if self.nonzero & (1 << 29) != 0 {
            return None;
        }
        let kind = frame.kind();
        let raw = frame.pm25();
        let mut coarse = None;
        let pm25 = match (self.model, kind) {
            (Model::Meb1, Kind::H44) => {
                let pm = if raw == 1 && self.remaining != 0 {
                    self.remaining -= 1;
                    u16::from(self.held)
                } else {
                    raw.clamp(1, 600)
                };
                let index = if frame.error() & 15 == 1 {
                    let delta = frame.words()[2].saturating_sub(pm);
                    (u32::from(delta) * 13 / 20) as u16
                } else {
                    frame.words()[3]
                };
                coarse = Some(CoarseIndex::from_raw(index));
                pm
            }
            (Model::Za1, Kind::H44) => raw.max(1),
            (Model::Za1 | Model::Meb1, _) => return None,
            (Model::Mb5 | Model::Vb4, Kind::H42) => stock_h42(raw),
            (Model::Vb4, Kind::H44) if self.last == Some(Kind::H44) => {
                // The autodetection frame sets the type only. Dedicated
                // frames then populate the secondary word at bytes 10–11.
                coarse = Some(CoarseIndex::from_raw(frame.words()[3]));
                raw
            }
            _ => raw,
        };
        self.last = Some(kind);
        Some(Sample { pm25, coarse })
    }
}
