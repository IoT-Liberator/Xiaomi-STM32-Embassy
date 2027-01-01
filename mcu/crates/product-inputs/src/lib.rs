//! Per-product sensor and panel input formats. Pin selection, scheduling, physical
//! I²C transactions and button/gesture actions are supplied by the caller.
#![no_std]
#![forbid(unsafe_code)]

pub mod gas;
mod particles;
pub use drv_pms::stock_h42;
pub use drv_sensirion::{FrameError, Reading};
pub use gas::{Gas, GasSample};
pub use particles::Sample;

pub use purifier_profiles::{BufferedModel, Hardware};

/// The SHT4x of a model, by its rounding. None: it has a SHT3x, which measures every second by
/// itself and is asked for the latest result. Both are at the same address.
#[must_use]
pub const fn on_request_climate(model: BufferedModel) -> Option<drv_sht4x::Conversion> {
    use purifier_profiles::sensors::Climate;
    match model.hardware().climate() {
        Climate::Periodic => None,
        Climate::MilliUnits => Some(drv_sht4x::Conversion::MilliUnits),
        Climate::WholePercent => Some(drv_sht4x::Conversion::WholePercent),
    }
}

/// Read this register after a falling interrupt edge.
pub const ELITE_TOUCH_STATUS: u8 = 0x22;
/// Four active-high touch channels, in hardware order.
#[must_use]
pub const fn elite_keys(raw: u8) -> u8 {
    raw & 0x0f
}

/// Touch state between the controller's signals. Its line falls at each change,
/// a touch or a release, and rises once the status is read. A held key gives no
/// further signal, so the last status stands until the next one is read.
#[derive(Default)]
pub struct EliteTouch {
    down: u8,
    unread: bool,
}
impl EliteTouch {
    /// No key down, nothing to read.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            down: 0,
            unread: false,
        }
    }
    /// Whether to read [`ELITE_TOUCH_STATUS`] now. While a key is down the
    /// answer is always yes, so a lost release signal cannot leave it held.
    pub fn due(&mut self, signalled: bool) -> bool {
        self.unread |= signalled;
        self.unread || self.down != 0
    }
    /// Take the outcome of that read. A failed one is repeated at the next
    /// sample and says nothing about the keys.
    pub fn read(&mut self, status: Option<u8>) -> Option<u8> {
        self.unread = status.is_none();
        self.down = elite_keys(status?);
        Some(self.down)
    }
}

/// Reader register protocol, independent of the filter tag format.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reader {
    /// CLRC663-compatible FIFO at 0x05.
    Clrc663,
    /// Elite alternate layout, FIFO 0x09. A separate driver is needed.
    Alternate,
    /// Inconclusive probe, including absent device.
    Unknown,
}

/// Interpret the register observations allowed by the attached reader's probe policy.
/// The alternate probe uses register 0x37 after reset low then high. The CLRC663
/// probe reads 0x7f after reset high then low. This selector performs no I/O.
#[must_use]
pub const fn reader(
    probe: purifier_profiles::sensors::RfidProbe,
    reg37: Option<u8>,
    reg7f: Option<u8>,
) -> Reader {
    use purifier_profiles::sensors::RfidProbe;
    if matches!(probe, RfidProbe::AlternateThenClrc663) && matches!(reg37, Some(0xa1)) {
        Reader::Alternate
    } else if matches!(reg7f, Some(0x18 | 0x1a)) {
        Reader::Clrc663
    } else {
        Reader::Unknown
    }
}

/// Smartmi PA10 stream. Emit one raw event per validated frame. The panel
/// service applies the eight-observation policy for gesture five.
#[derive(Default)]
pub struct Gestures {
    pos: u8,
    id: u8,
}
impl Gestures {
    /// Start waiting for the sync byte.
    #[must_use]
    pub const fn new() -> Self {
        Self { pos: 0, id: 0 }
    }
    /// Validate the complete five-byte message, including the per-ID check
    /// byte. A sync byte inside an incomplete frame restarts the decoder.
    pub fn push(&mut self, byte: u8, enabled: bool) -> Option<u8> {
        const CHECK: [u8; 5] = [0xbf, 0x92, 0x66, 0xc8, 0x3c];
        if !enabled {
            self.pos = 0;
            return None;
        }
        self.pos = match (self.pos, byte) {
            (_, 0x1a) => 1,
            (1, 0) => 2,
            (2, 1..=5) => {
                self.id = byte;
                3
            }
            (3, 0) => 4,
            (4, b) if b == CHECK[usize::from(self.id - 1)] => {
                self.pos = 0;
                return Some(self.id);
            }
            _ => 0,
        };
        None
    }
}
