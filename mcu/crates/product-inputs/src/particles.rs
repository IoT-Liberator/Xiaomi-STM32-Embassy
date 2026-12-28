//! Decode particle measurements for the OLED purifiers. `Particles::push`
//! delegates measurement framing and resynchronisation to `drv_pms::Parser`
//! in `crates/drivers/pms/src/lib.rs`. This path requires both length bytes
//! to match 0x001C. H43 identity exchanges use the separate `AnswerParser`.
use super::Model;
use drv_pms::{
    Kind, Parser,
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
    /// Service 91:10 compatibility value from [`drv_pms::Reading::compatibility_pm1`].
    pub pm1: Option<u16>,
    /// Service 91:11 compatibility value from [`drv_pms::Reading::compatibility_pm10`].
    pub pm10: Option<u16>,
    /// H42 PM10 in µg/m³ from [`drv_pms::Reading::physical_pm10`].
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

/// Particle frame decoder. The caller timestamps completed frames and expires
/// their readings and metadata together.
pub struct Particles {
    model: Model,
    parser: Parser,
    latest_kind: Option<Kind>,
    plugged: Plugged,
    asking: Asking,
    answers: AnswerParser,
    identity: Identity,
}
impl Particles {
    /// Begin listening for any of the supported frame headers.
    #[must_use]
    pub const fn new(model: Model) -> Self {
        Self {
            model,
            parser: Parser::new(),
            latest_kind: None,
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

    /// Kind of the latest validated frame.
    #[must_use]
    pub const fn kind(&self) -> Option<Kind> {
        self.latest_kind
    }

    /// Serial number of an identified H43 sensor when the latest frame is H43.
    #[must_use]
    pub const fn serial(&self) -> Option<[u16; 5]> {
        match self.latest_kind {
            Some(Kind::H43) => self.identity.serial,
            _ => None,
        }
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

    /// Discard partial UART data, including an incomplete H43 answer. Keep
    /// the current question and previously validated sensor identity.
    pub fn reset(&mut self) {
        self.parser.reset();
        self.answers.reset();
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
        let frame = self
            .parser
            .push_measurement(byte, drv_pms::LengthCheck::BothBytes)?;
        let kind = frame.kind();
        self.latest_kind = Some(kind);
        let (first, changed) = self.plugged.track(kind);
        if changed {
            self.identity = Identity::default();
        }
        // The first request stops H43 streaming. Only these boards have the
        // command path and a known low-pulse recovery path for it.
        if (first || changed)
            && kind == Kind::H43
            && matches!(
                self.model.hardware(),
                Hardware::Mb3 | Hardware::Mb5 | Hardware::Vb4
            )
        {
            self.asking = Asking::Question(0, None);
        }
        let raw = frame.pm25();
        let pm25 = match (self.model.hardware(), kind) {
            (Hardware::Meb1, Kind::H44) => raw.clamp(1, 600),
            (Hardware::Za1, Kind::H44) => raw.max(1),
            (Hardware::Mb3, Kind::H42) => frame.reported_pm25(),
            (_, Kind::H42) => drv_pms::stock_h42(raw),
            (_, Kind::H43) => match self.identity.calibration {
                Some(coefficient) => cubic::uncalibrate(raw, coefficient),
                None => raw,
            },
            _ => raw,
        };
        Some(Sample {
            pm25,
            coarse: CoarseIndex::from_frame(&frame),
            pm1: frame.compatibility_pm1(),
            pm10: frame.compatibility_pm10(),
            display_pm10: frame.physical_pm10(),
            fan: frame.fan_speed(),
        })
    }
}
