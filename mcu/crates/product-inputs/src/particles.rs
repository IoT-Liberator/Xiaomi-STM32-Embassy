//! Particle readings of Elite, 4, 4 Pro and Smartmi from the frames of their sensors.
use super::Model;
use drv_pms::{
    Kind, Parser, Reading,
    cubic::{self, AnswerParser, Identity},
};
use purifier_profiles::Hardware;
use purifier_sensors::pm::{CoarseIndex, Plugged};

/// One valid received frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Profile-adjusted PM2.5.
    pub pm25: u16,
    /// Unitless coarse-particle index, only when present and usable.
    pub coarse: Option<CoarseIndex>,
    /// Service 91:10 compatibility value from [`Reading::pm1`].
    pub pm1: Option<u16>,
    /// Service 91:11 compatibility value from [`Reading::pm10`].
    pub pm10: Option<u16>,
    /// H42 PM10 in µg/m³ from [`Reading::physical_pm10`].
    pub display_pm10: Option<u16>,
    /// Speed of the sensor's own fan, only from an H42 sensor.
    pub fan: Option<u16>,
}

/// Longest wait for one answer of an H43 sensor.
const ANSWER_MS: u64 = 500;
/// A low pulse of a second on its line makes an H43 sensor send frames again.
/// The rest covers the length of a pass.
const PULSE_MS: u64 = 1100;
/// What an H43 sensor is asked, and the command its answer repeats.
const QUESTIONS: [([u8; 4], u8); 3] = [
    (cubic::REQ_VERSION, cubic::CMD_VERSION),
    (cubic::REQ_SERIAL, cubic::CMD_SERIAL),
    (cubic::REQ_CALIBRATION, cubic::CMD_CALIBRATION),
];

/// Questions to an H43 sensor. The first one stops its frames.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Asking {
    No,
    /// This question is next, or waits for its answer until then.
    Question(usize, Option<u64>),
    /// The line is low until then.
    Pulse(u64),
}

/// What the sensor's lines have to do now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// Bytes to send.
    pub send: Option<[u8; 4]>,
    /// The sensor has to run (true) or its line has to be low (false),
    /// whatever its schedule says.
    pub hold: Option<bool>,
}

/// Byte stream shared by the four board profiles. The task timestamps each
/// returned sample and lets its previous reading expire after invalid frames.
pub struct Particles {
    model: Model,
    parser: Parser,
    nonzero: u32,
    last: Option<Kind>,
    plugged: Plugged,
    asking: Asking,
    answers: AnswerParser,
    identity: Identity,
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
            plugged: Plugged::new(),
            asking: Asking::No,
            answers: AnswerParser::new(),
            identity: Identity {
                version: None,
                serial: None,
                calibration: None,
            },
        }
    }

    /// Kind of the sensor in use.
    #[must_use]
    pub const fn kind(&self) -> Option<Kind> {
        self.plugged.kind()
    }

    /// Serial number of an identified H43 sensor.
    #[must_use]
    pub const fn serial(&self) -> Option<[u16; 5]> {
        self.identity.serial
    }

    /// Go on with the questions to an H43 sensor. Call in every pass.
    pub fn line(&mut self, now: u64) -> Line {
        let mut line = Line::default();
        if let Asking::Question(index, Some(until)) = self.asking
            && now >= until
        {
            self.asking = Asking::Question(index.saturating_add(1), None);
        }
        if let Asking::Question(index, None) = self.asking {
            self.answers.reset();
            self.asking = if let Some((request, _)) = QUESTIONS.get(index) {
                line.send = Some(*request);
                Asking::Question(index, Some(now.saturating_add(ANSWER_MS)))
            } else {
                Asking::Pulse(now.saturating_add(PULSE_MS))
            };
        }
        if let Asking::Pulse(until) = self.asking
            && now >= until
        {
            self.asking = Asking::No;
            self.reset();
        }
        line.hold = match self.asking {
            Asking::No => None,
            Asking::Question(..) => Some(true),
            Asking::Pulse(_) => Some(false),
        };
        line
    }

    /// Discard partial UART data after a receive error.
    pub fn reset(&mut self) {
        self.parser.reset();
        self.nonzero = 0;
    }

    /// Consume one byte. Malformed lengths and bad sums never refresh a sample.
    pub fn push(&mut self, byte: u8) -> Option<Sample> {
        if let Asking::Question(index, Some(_)) = self.asking {
            if let Some(answer) = self.answers.push(byte) {
                self.identity.take(&answer);
                if QUESTIONS.get(index).is_some_and(|q| q.1 == answer.cmd) {
                    self.asking = Asking::Question(index.saturating_add(1), None);
                }
            }
            return None;
        }
        // The common 3H parser checks only the low length byte. Track the high
        // byte (position 2 of 32) without buffering the frame a second time.
        self.nonzero = (self.nonzero << 1) | u32::from(byte != 0);
        let frame = self.parser.push(byte)?;
        if self.nonzero & (1 << 29) != 0 {
            return None;
        }
        let kind = frame.kind();
        if matches!(self.model.hardware(), Hardware::Za1 | Hardware::Meb1) && kind != Kind::H44 {
            return None;
        }
        let (first, changed) = self.plugged.track(kind);
        if changed {
            self.identity = Identity::default();
        }
        if (first || changed) && kind == Kind::H43 {
            self.asking = Asking::Question(0, None);
        }
        let raw = frame.pm25();
        let pm25 = match (self.model.hardware(), kind) {
            (Hardware::Meb1, Kind::H44) => raw.clamp(1, 600),
            (Hardware::Za1, Kind::H44) => raw.max(1),
            (Hardware::Mb3 | Hardware::Mb5 | Hardware::Vb4, Kind::H42) => drv_pms::stock_h42(raw),
            (_, Kind::H43) => match self.identity.calibration {
                Some(coefficient) => cubic::uncalibrate(raw, coefficient),
                None => raw,
            },
            _ => raw,
        };
        let coarse = self.coarse_index(&frame, pm25);
        self.last = Some(kind);
        Some(Sample {
            pm25,
            coarse,
            pm1: frame.pm1(),
            pm10: frame.pm10(),
            display_pm10: frame.physical_pm10(),
            fan: frame.fan_speed(),
        })
    }

    /// The H44 header is shared. Only these proven board and frame combinations
    /// give a meaning to the secondary word.
    fn coarse_index(&self, frame: &Reading, pm25: u16) -> Option<CoarseIndex> {
        if frame.kind() != Kind::H44 {
            return None;
        }
        let index = match self.model.hardware() {
            Hardware::Meb1 if frame.error() & 15 == 1 => {
                let delta = frame.words()[2].saturating_sub(pm25);
                (u32::from(delta) * 13 / 20) as u16
            }
            Hardware::Meb1 => frame.words()[3],
            // The first H44 frame sets the type. The next one populates the
            // index at bytes 10–11. A different frame kind loses the index at once.
            Hardware::Vb4 if self.last == Some(Kind::H44) => frame.words()[3],
            _ => return None,
        };
        Some(CoarseIndex::from_raw(index))
    }
}
