//! Per-product sensor and EEPROM formats. Pin selection, scheduling, physical
//! I²C transactions and button/gesture actions are supplied by the caller.
#![no_std]
#![forbid(unsafe_code)]

pub mod gas;
pub mod nv;
mod particles;
pub use drv_pms::stock_h42;
pub use drv_sensirion::{FrameError, Reading};
pub use gas::{Gas, GasSample};
pub use particles::{Line, Particles, Sample};

/// Board family selected by the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// Xiaomi Elite.
    Meb1,
    /// Xiaomi 4.
    Mb5,
    /// Xiaomi 4 with another controller: the same but for its name.
    Mb5a,
    /// Xiaomi 4 Pro.
    Vb4,
    /// Smartmi.
    Za1,
    /// Xiaomi 3H.
    Mb3,
}

/// Periodic start or restart command. Single-shot devices have no start command.
#[must_use]
pub const fn climate_start(model: Model) -> Option<[u8; 2]> {
    match model {
        Model::Za1 | Model::Mb3 => Some(drv_sht3x::CMD_START_PERIODIC),
        _ => None,
    }
}

/// Conversion request and delay in milliseconds. Keep the SHT3x fetch/read
/// pair together. Other clients can use the bus during the SHT4x delay.
#[must_use]
pub const fn climate_request(model: Model) -> (&'static [u8], u32) {
    use drv_sht4x::{Conversion, MEASURE};
    match model {
        Model::Za1 | Model::Mb3 => (&drv_sht3x::CMD_FETCH, 0),
        Model::Meb1 => (&[MEASURE], Conversion::MilliUnits.delay_ms()),
        Model::Mb5 | Model::Mb5a | Model::Vb4 => (&[MEASURE], Conversion::WholePercent.delay_ms()),
    }
}

/// Decode climate readings in tenths of a degree and tenths of a percent.
/// CRC validation and signed temperatures are retained on all boards.
pub fn climate(model: Model, frame: &[u8; 6]) -> Result<Reading, FrameError> {
    match model {
        Model::Za1 | Model::Mb3 => drv_sht3x::decode(frame),
        Model::Meb1 => drv_sht4x::Conversion::MilliUnits.decode(frame),
        Model::Mb5 | Model::Mb5a | Model::Vb4 => drv_sht4x::Conversion::WholePercent.decode(frame),
    }
}

/// Elite CKS05T address, on the same bus as its climate sensor.
pub const ELITE_TOUCH_ADDRESS: u8 = 0x15;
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

/// Select the protocol after probing the candidate readers at address 0x28.
/// Elite first uses reset low then high and reads 0x37. The CLRC path uses
/// reset high then low, reading 0x7f. No writes are made by this selector.
#[must_use]
pub const fn reader(model: Model, reg37: Option<u8>, reg7f: Option<u8>) -> Reader {
    if matches!(model, Model::Meb1) && matches!(reg37, Some(0xa1)) {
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
