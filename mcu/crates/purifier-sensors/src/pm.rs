//! PM UART ingestion, independent of pin assignments, calibration and TX support.
use drv_pms::{FRAME_LEN, Kind, Parser, Reading};
use embedded_io_async::Read;

/// A coarse-particle index has no physical unit. It must not be sent as PM10.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CoarseIndex(u8);
impl CoarseIndex {
    /// Clamp a model-specific index to its reported range.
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

/// Interpretation of the secondary channel, selected by product policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Secondary {
    /// PM10 concentration in µg/m³.
    Pm10(u16),
    /// Unitless coarse-particle indicator.
    Index(CoarseIndex),
}

impl Secondary {
    /// Only physical concentrations may populate link PM10 telemetry.
    #[must_use]
    pub const fn pm10(self) -> Option<u16> {
        match self {
            Self::Pm10(v) => Some(v),
            Self::Index(_) => None,
        }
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
    /// Request the product's identification sequence before resuming the stream.
    pub identify: bool,
}

/// Selection of sensor kinds and whether the board supports a Cubic TX/SET sequence.
#[derive(Clone, Copy, Debug)]
pub enum Protocol {
    /// Only accept 44 4D.
    H44,
    /// Detect 42/43/44, without interrupting the byte stream.
    Auto,
    /// Detect 42/43/44 and ask for identity on the first frame if it is H43.
    AutoWithCubic,
}

/// Streaming receiver. Only the optional identification routine needs a transmitter.
pub struct Receiver {
    parser: Parser,
    protocol: Protocol,
    first: bool,
}
impl Receiver {
    /// Start a new sensor session.
    #[must_use]
    pub const fn new(protocol: Protocol) -> Self {
        Self {
            parser: Parser::new(),
            protocol,
            first: true,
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
            if let Some(raw) = self.parser.push(byte) {
                if matches!(self.protocol, Protocol::H44) && raw.kind() != Kind::H44 {
                    continue;
                }
                let first = core::mem::take(&mut self.first);
                let identify = first
                    && matches!(self.protocol, Protocol::AutoWithCubic)
                    && raw.kind() == Kind::H43;
                result = Some(Sample {
                    at_ms: now(),
                    raw,
                    first,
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
