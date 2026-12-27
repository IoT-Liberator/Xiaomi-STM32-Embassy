//! Reception of particle sensor frames, independent of pins and calibration.
use drv_pms::{FRAME_LEN, Kind, Parser, Reading};
use embedded_io_async::Read;

/// A coarse-particle index has no physical unit. It must not be sent as PM10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoarseIndex(u8);
impl CoarseIndex {
    /// Apply the Elite interpretation to every H44 stream. Neither the
    /// difference nor the direct word establishes a PM10 concentration.
    #[must_use]
    pub fn from_frame(frame: &Reading) -> Option<Self> {
        if frame.kind() != Kind::H44 {
            return None;
        }
        let words = frame.words();
        let index = if frame.error() & 0x0f == 1 {
            let difference = words[2].saturating_sub(frame.pm25());
            (u32::from(difference) * 13 / 20) as u16
        } else {
            words[3]
        };
        Some(Self::from_raw(index))
    }

    /// Clamp a decoded index to its reported range.
    #[must_use]
    pub fn from_raw(value: u16) -> Self {
        Self(value.clamp(1, 100) as u8)
    }
    /// Index, 1 through 100.
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }
}

/// A valid sample, already stamped at reception.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Time of frame completion in milliseconds since boot.
    pub at_ms: u64,
    /// Uncalibrated sensor data for the model's policy.
    pub raw: Reading,
    /// First accepted frame of this session.
    pub first: bool,
    /// Another kind of sensor was plugged in: what is known of the one before does not apply.
    pub changed: bool,
    /// An H43 sensor is new: ask for its identity before receiving again.
    pub identify: bool,
}

/// Frames in a row of another kind that count as another sensor.
const CHANGE_FRAMES: u8 = 3;

/// Which kind of sensor is plugged in.
#[derive(Default)]
pub struct Plugged {
    /// Kind of the sensor in use, `None` before the first frame.
    kind: Option<Kind>,
    /// Another kind and how many frames of it came in a row.
    other: Option<(Kind, u8)>,
}
impl Plugged {
    /// No frame yet.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            kind: None,
            other: None,
        }
    }

    /// The sensor in use.
    #[must_use]
    pub const fn kind(&self) -> Option<Kind> {
        self.kind
    }

    /// Whether this frame is the first of all or, after a few of its kind, changes the sensor.
    pub fn track(&mut self, kind: Kind) -> (bool, bool) {
        let Some(known) = self.kind else {
            self.kind = Some(kind);
            return (true, false);
        };
        if kind == known {
            self.other = None;
            return (false, false);
        }
        let seen = match self.other {
            Some((k, n)) if k == kind => n.saturating_add(1),
            _ => 1,
        };
        if seen < CHANGE_FRAMES {
            self.other = Some((kind, seen));
            return (false, false);
        }
        self.kind = Some(kind);
        self.other = None;
        (false, true)
    }
}

/// Streaming receiver for all kinds of sensor.
#[derive(Default)]
pub struct Receiver {
    parser: Parser,
    plugged: Plugged,
}
impl Receiver {
    /// Start a new sensor session.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            parser: Parser::new(),
            plugged: Plugged::new(),
        }
    }

    /// Consume one UART batch. At most one frame can complete in FRAME_LEN bytes.
    /// A partial next frame is preserved unless an identity exchange interrupts RX.
    pub async fn receive<R: Read>(
        &mut self,
        uart: &mut R,
        now: impl Fn() -> u64,
    ) -> Result<Option<Sample>, R::Error> {
        let mut buf = [0; FRAME_LEN];
        let n = match uart.read(&mut buf).await {
            Ok(n) => n,
            Err(error) => {
                self.parser.reset();
                return Err(error);
            }
        };
        let mut result = None;
        for &byte in &buf[..n] {
            if let Some(raw) = self
                .parser
                .push_measurement(byte, drv_pms::LengthCheck::LowByte)
            {
                let (first, changed) = self.plugged.track(raw.kind());
                let identify = (first || changed) && raw.kind() == Kind::H43;
                result = Some(Sample {
                    at_ms: now(),
                    raw,
                    first,
                    changed,
                    identify,
                });
                if identify {
                    self.parser.reset();
                    break;
                }
            }
        }
        Ok(result)
    }
}
