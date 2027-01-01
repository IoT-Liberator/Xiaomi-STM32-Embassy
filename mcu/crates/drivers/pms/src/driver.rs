//! One particle session per UART. The owner timestamps each RX batch before
//! queueing. Bytes in a batch share the same timestamp. Only the checksum
//! byte of a measurement accepted by parser.rs updates `last_ms`. Answer reception and
//! line control have independent deadlines.
//!
//! For H43, `accept` publishes before identification. cubic.rs validates
//! replies and calibrates the mass. control.rs sends Wake and waits for
//! an actual frame before declaring recovery. Only a board providing
//! `particle_recovery_ms` can request a pulse. Without one, the measurement
//! expires on its original clock in purifier-runtime/src/fresh_readings.rs.
//! The shared scenarios in sim/cortexsim/tests/particles/dialogue.rs
//! check both paths. oled.rs supplies the powered panel setup.

use crate::{
    CoarseIndex, FRAME_LEN, Kind, Line, Parser, Reading, State, Stats,
    control::Control,
    cubic::{self, AnswerParser, Identity},
};

/// A usable measurement. A missing channel is distinct from a measured zero.
/// Consumers expire all channels from `at_ms` using the shared sample lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Time of the last byte in milliseconds since boot.
    pub at_ms: u64,
    /// Unmodified data words, including service 91 compatibility fields.
    pub raw: Reading,
    /// PM2.5 for control and display after H42 conversion or Cubic calibration.
    pub pm25: u16,
    /// Unitless control index of this frame only.
    pub coarse: Option<CoarseIndex>,
    /// First accepted measurement since startup.
    pub first: bool,
    /// A different sensor signature has persisted for three frames.
    pub changed: bool,
    /// This frame triggered the automatic Cubic exchange.
    pub identify: bool,
}

/// An identical replacement cannot reliably be detected from measurement
/// words. A new format or version byte is evidence for a new identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Signature {
    kind: Kind,
    version: u8,
}

#[derive(Clone, Debug)]
struct Sensor {
    confirmed: Option<Signature>,
    latest: Option<Signature>,
    consecutive: u8,
    identity: Identity,
}

impl Sensor {
    const fn new() -> Self {
        Self {
            confirmed: None,
            latest: None,
            consecutive: 0,
            identity: Identity {
                version: None,
                serial: None,
                calibration: None,
            },
        }
    }

    fn observe(&mut self, frame: &Reading) -> (bool, bool) {
        let signature = Signature {
            kind: frame.kind(),
            version: frame.version(),
        };
        self.consecutive = if self.latest == Some(signature) {
            self.consecutive.saturating_add(1)
        } else {
            1
        };
        self.latest = Some(signature);
        let first = self.confirmed.is_none();
        let changed = !first && self.confirmed != self.latest && self.consecutive >= 3;
        if first || changed {
            self.confirmed = self.latest;
            self.identity = Identity::default();
        }
        (first, changed)
    }

    fn cubic(&self) -> bool {
        self.confirmed == self.latest && self.latest.is_some_and(|s| s.kind == Kind::H43)
    }
}

/// Nonblocking receiver, identity and recovery engine for a single sensor.
/// The hardware owner supplies timing, UART access and any qualified pulse.
#[derive(Clone, Debug)]
pub struct Driver {
    parser: Parser,
    answers: AnswerParser,
    sensor: Sensor,
    control: Control,
    automatic: bool,
    deferred: bool,
    last_ms: Option<u64>,
    frame: [u8; FRAME_LEN],
}

impl Driver {
    /// Select the duration of an optional qualified
    /// recovery pulse. `None` never requests a GPIO transition.
    #[must_use]
    pub const fn new(recovery_ms: Option<u16>) -> Self {
        Self {
            parser: Parser::new(),
            answers: AnswerParser::new(),
            sensor: Sensor::new(),
            control: Control::new(recovery_ms),
            automatic: true,
            deferred: false,
            last_ms: None,
            frame: [0; FRAME_LEN],
        }
    }

    /// Consume every received byte, including while waiting for an identity
    /// reply. During an active raw diagnostic the owner captures the bytes
    /// upstream and they cannot become measurements.
    pub fn push(&mut self, at_ms: u64, byte: u8) -> Option<Sample> {
        if self.state() == State::Suspended {
            return None;
        }
        let in_measurement = self.parser.in_measurement();
        if let Some(raw) = self.parser.push_measurement(byte) {
            self.answers.reset();
            return Some(self.accept(at_ms, raw));
        }
        // Never start an answer inside a measurement. Feed the measurement
        // parser in parallel so a truncated reply cannot hide a valid frame.
        if let Some(cmd) = self.control.expected()
            && let Some(answer) = self.answers.push_stream(byte, in_measurement, Some(cmd))
        {
            self.parser.reset();
            self.control
                .answer(at_ms, &answer, &mut self.sensor.identity);
        }
        None
    }

    fn accept(&mut self, at_ms: u64, raw: Reading) -> Sample {
        self.frame = self.parser.accepted_frame();
        self.last_ms = Some(at_ms);
        let (first, changed) = self.sensor.observe(&raw);
        self.control.measurement(at_ms, changed);
        if first || changed {
            self.deferred = raw.kind() == Kind::H43;
        }
        let identify = self.deferred && self.automatic && self.identify();
        let pm25 = match self.identity().calibration {
            Some(coefficient) => cubic::uncalibrate(raw.pm25(), coefficient),
            None => raw.reported_pm25(),
        };
        Sample {
            at_ms,
            raw,
            pm25,
            coarse: CoarseIndex::from_frame(&raw),
            first,
            changed,
            identify,
        }
    }

    /// Acknowledge a falling edge on the optional recovery line. Call once
    /// after the actual transition if a control pass can delay the pin write.
    pub fn control_fell(&mut self, at_ms: u64) {
        self.control.control_fell(at_ms);
    }

    /// Advance deadlines and return at most one UART packet. Call on every
    /// scheduler pass even when no bytes arrive.
    pub fn poll(&mut self, now_ms: u64) -> Line {
        let pulsing = self.control.pulsing();
        let line = self.control.poll(now_ms);
        if pulsing != self.control.pulsing() {
            // Neither edge of a qualified pulse guarantees byte continuity.
            self.reset();
        } else if line.send.is_some() {
            self.answers.reset();
        }
        line
    }

    /// Complete the UART write obtained from [`Self::poll`]. A successful
    /// write cannot establish that the sensor answered or began streaming.
    pub fn transmitted(&mut self, now_ms: u64, success: bool) {
        self.control.transmitted(now_ms, success);
    }

    /// Current dialogue progress.
    #[must_use]
    pub fn state(&self) -> State {
        self.control.state()
    }

    /// A UART or recovery operation owns the stream.
    #[must_use]
    pub fn busy(&self) -> bool {
        matches!(
            self.state(),
            State::Identifying | State::Waking | State::Recovering | State::Suspended
        )
    }

    /// Most recent reported transmission outcome, absent while writing.
    #[must_use]
    pub fn last_tx(&self) -> Option<bool> {
        self.control.last_tx
    }

    /// Format of the most recent usable measurement, before swap debounce.
    #[must_use]
    pub fn kind(&self) -> Option<Kind> {
        self.sensor.latest.map(|s| s.kind)
    }

    /// Only expose identification while the current signature matches it.
    #[must_use]
    pub fn identity(&self) -> Identity {
        if self.sensor.cubic() {
            self.sensor.identity
        } else {
            Identity::default()
        }
    }

    /// Exact bytes of the last accepted measurement. No re-encoding.
    #[must_use]
    pub fn frame(&self) -> Option<&[u8; FRAME_LEN]> {
        self.last_ms.map(|_| &self.frame)
    }

    /// Acquisition time of the last complete usable measurement.
    #[must_use]
    pub fn last_ms(&self) -> Option<u64> {
        self.last_ms
    }

    /// Cumulative receiver counters.
    #[must_use]
    pub fn stats(&self) -> Stats {
        self.parser.stats()
    }

    /// Discard incomplete packets without refreshing data or retrying TX.
    pub fn reset(&mut self) {
        self.parser.reset();
        self.answers.reset();
    }

    /// A discontinuity reported by the UART owner invalidates both prefixes.
    pub fn uart_error(&mut self) {
        self.parser.note_uart_error();
        self.reset();
    }

    /// Defer automatic identification for a measurement-first diagnostic.
    /// Enabling allows the next eligible measurement to start the exchange.
    pub fn set_identification_enabled(&mut self, enabled: bool) {
        self.automatic = enabled;
    }

    /// Request a fresh identity. A failed or partial exchange cannot retain
    /// the previous unit's calibration or serial number.
    pub fn identify(&mut self) -> bool {
        if !self.sensor.cubic() || self.busy() || self.state() == State::Sleeping {
            return false;
        }
        self.sensor.identity = Identity::default();
        self.deferred = false;
        self.control.identify();
        true
    }

    /// Request E4 Wake for an identified H42 or H43 frame format.
    pub fn wake(&mut self) -> bool {
        if self.busy()
            || self.state() == State::Sleeping
            || !matches!(self.kind(), Some(Kind::H42 | Kind::H43))
        {
            return false;
        }
        self.control.wake(self.kind(), true);
        true
    }

    /// Request the configured hardware pulse if available and awake.
    pub fn recover(&mut self) -> bool {
        !self.busy() && self.state() != State::Sleeping && self.control.recover()
    }

    /// Apply a power schedule transition. Only H43 gets automatic E4
    /// commands. Physical supply and qualified line control stay with the
    /// caller. While a Sleep write is pending, keep the line awake.
    pub fn set_active(&mut self, active: bool) {
        if active == (self.state() != State::Sleeping) {
            return;
        }
        self.reset();
        if active {
            self.control.wake(self.kind(), false);
        } else {
            self.automatic = true;
            self.control.sleep(self.kind());
        }
    }

    /// Allow a separate authorized operation to own the bytes, without a
    /// second UART reader. Can be acquired before the first measurement.
    pub fn suspend(&mut self) -> bool {
        if self.busy() || self.state() == State::Sleeping {
            return false;
        }
        self.reset();
        self.control.suspend();
        true
    }

    /// Cancel an explicit identification when its caller loses authorization.
    /// Drop any pending question. A normal Wake can still restore the stream.
    pub fn cancel_identification(&mut self) {
        if self.state() == State::Identifying {
            self.reset();
            self.control.wake(self.kind(), false);
        }
    }

    /// Leave diagnostic mode and restore automatic operation. A sensor
    /// without a known wake command returns to passive listening.
    pub fn resume(&mut self) {
        self.automatic = true;
        if self.state() == State::Suspended {
            self.reset();
            self.control.wake(self.kind(), true);
        }
    }
}
