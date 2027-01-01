//! Nonblocking Cubic command sequencing. Callers complete each UART write
//! before polling for another. TX success, an identity reply and a new
//! measurement are three distinct observations.

use crate::{
    Kind,
    cubic::{self, Answer, Identity},
};

/// Deadline for writing a command through the final stop bit on either UART adapter.
pub const WRITE_MS: u64 = 60;
/// One wire transaction can wait for an answer for half a second.
const ANSWER_MS: u64 = 500;
/// Allow one nominal 1 Hz sample plus the 32-byte transfer and scheduling
/// margin. Only a new valid measurement establishes that streaming resumed.
const STREAM_MS: u64 = 1100;

/// Requests from the protocol engine to the sole owner of the UART and pins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// One packet to transmit. Report completion with `Driver::transmitted`.
    pub send: Option<&'static [u8]>,
    /// `Some(true)` keeps the sensor awake, `Some(false)` requests a
    /// qualified low recovery pulse. `None` leaves the schedule unchanged.
    pub hold: Option<bool>,
}

/// Progress of the current sensor dialogue. This is separate from the
/// five-second freshness policy applied to each timestamped sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No complete measurement yet.
    Listening,
    /// Reading version, serial and calibration.
    Identifying,
    /// Sending Wake or waiting for the first measurement after Wake.
    Waking,
    /// Pulsing a qualified control line or awaiting a frame after release.
    Recovering,
    /// Have seen a valid measurement in normal operation.
    Streaming,
    /// No measurement during the recovery window. Passive RX continues.
    Silent,
    /// The application requested a sleeping sensor.
    Sleeping,
    /// An authorized diagnostic owns the stream.
    Suspended,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Version,
    Serial,
    Calibration,
    Wake(Kind),
    Sleep,
}

impl Command {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Version => &cubic::REQ_VERSION,
            Self::Serial => &cubic::REQ_SERIAL,
            Self::Calibration => &cubic::REQ_CALIBRATION,
            Self::Wake(Kind::H42) => &[0x42, 0x4d, 0xe4, 0, 1, 1, 0x74],
            Self::Wake(_) => &cubic::WAKE,
            Self::Sleep => &cubic::SLEEP,
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Version => Self::Serial,
            Self::Serial => Self::Calibration,
            _ => Self::Wake(Kind::H43),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Phase {
    Listening,
    Streaming,
    Send(Command),
    Transmitting(Command),
    Answer { request: Command, sent_ms: u64 },
    AfterWake(u64),
    StartPulse,
    Pulsing(u64),
    AfterPulse(u64),
    Silent,
    Sleeping,
    Suspended,
}

#[derive(Clone, Debug)]
pub(crate) struct Control {
    phase: Phase,
    pulse_ms: Option<u16>,
    pub(crate) last_tx: Option<bool>,
}

impl Control {
    pub(crate) const fn new(pulse_ms: Option<u16>) -> Self {
        Self {
            phase: Phase::Listening,
            pulse_ms,
            last_tx: None,
        }
    }

    pub(crate) fn state(&self) -> State {
        match self.phase {
            Phase::Listening => State::Listening,
            Phase::Streaming => State::Streaming,
            Phase::Send(Command::Wake(_))
            | Phase::Transmitting(Command::Wake(_))
            | Phase::AfterWake(_) => State::Waking,
            Phase::Send(Command::Sleep) | Phase::Transmitting(Command::Sleep) | Phase::Sleeping => {
                State::Sleeping
            }
            Phase::Send(_) | Phase::Transmitting(_) | Phase::Answer { .. } => State::Identifying,
            Phase::StartPulse | Phase::Pulsing(_) | Phase::AfterPulse(_) => State::Recovering,
            Phase::Silent => State::Silent,
            Phase::Suspended => State::Suspended,
        }
    }

    pub(crate) fn pulsing(&self) -> bool {
        matches!(self.phase, Phase::Pulsing(_))
    }

    pub(crate) fn control_fell(&mut self, at_ms: u64) {
        if let (Phase::Pulsing(until), Some(duration)) = (&mut self.phase, self.pulse_ms) {
            *until = (*until).max(at_ms.saturating_add(u64::from(duration)));
        }
    }

    pub(crate) fn poll(&mut self, now: u64) -> Line {
        self.phase = match self.phase {
            Phase::Answer { request, sent_ms } if now.saturating_sub(sent_ms) >= ANSWER_MS => {
                Phase::Send(request.next())
            }
            Phase::AfterWake(start) if now.saturating_sub(start) >= STREAM_MS => Phase::StartPulse,
            Phase::Pulsing(until) if now >= until => Phase::AfterPulse(now),
            Phase::AfterPulse(start) if now.saturating_sub(start) >= STREAM_MS => Phase::Silent,
            phase => phase,
        };
        if let Phase::StartPulse = self.phase {
            self.phase = match self.pulse_ms {
                Some(ms) => Phase::Pulsing(now.saturating_add(u64::from(ms))),
                None => Phase::Silent,
            };
        }
        let mut line = Line::default();
        if let Phase::Send(command) = self.phase {
            line.send = Some(command.bytes());
            self.last_tx = None;
            self.phase = Phase::Transmitting(command);
        }
        line.hold = match self.phase {
            Phase::Transmitting(_)
            | Phase::Answer { .. }
            | Phase::AfterWake(_)
            | Phase::AfterPulse(_) => Some(true),
            Phase::Pulsing(_) => Some(false),
            _ => None,
        };
        line
    }

    pub(crate) fn transmitted(&mut self, now: u64, ok: bool) {
        let Phase::Transmitting(request) = self.phase else {
            return;
        };
        self.last_tx = Some(ok);
        self.phase = match request {
            Command::Sleep => Phase::Sleeping,
            Command::Wake(_) => Phase::AfterWake(now),
            _ if ok => Phase::Answer {
                request,
                sent_ms: now,
            },
            _ => Phase::Send(request.next()),
        };
    }

    pub(crate) fn expected(&self) -> Option<u8> {
        match self.phase {
            Phase::Answer { request, .. } => request.bytes().get(2).copied(),
            _ => None,
        }
    }

    pub(crate) fn answer(&mut self, at_ms: u64, answer: &Answer, identity: &mut Identity) {
        if let Phase::Answer { request, sent_ms } = self.phase
            && at_ms >= sent_ms
            && at_ms.saturating_sub(sent_ms) < ANSWER_MS
            && request.bytes().get(2) == Some(&answer.cmd)
            && identity.take(answer)
        {
            self.phase = Phase::Send(request.next());
        }
    }

    pub(crate) fn measurement(&mut self, at_ms: u64, replaced: bool) {
        if self.state() == State::Sleeping {
            return;
        }
        // A queued frame may predate the wake write or GPIO release.
        let resumed = match self.phase {
            Phase::AfterWake(start) | Phase::AfterPulse(start) => at_ms >= start,
            Phase::Listening | Phase::Silent => true,
            _ => false,
        };
        if replaced || resumed {
            self.phase = Phase::Streaming;
        }
    }

    pub(crate) fn identify(&mut self) {
        self.phase = Phase::Send(Command::Version);
    }

    pub(crate) fn sleep(&mut self, kind: Option<Kind>) {
        self.phase = match kind {
            Some(Kind::H43) => Phase::Send(Command::Sleep),
            _ => Phase::Sleeping,
        };
    }

    pub(crate) fn wake(&mut self, kind: Option<Kind>, explicit: bool) {
        self.phase = match kind {
            Some(Kind::H43) => Phase::Send(Command::Wake(Kind::H43)),
            Some(Kind::H42) if explicit => Phase::Send(Command::Wake(Kind::H42)),
            _ => Phase::Listening,
        };
    }

    pub(crate) fn recover(&mut self) -> bool {
        if self.pulse_ms.is_none() {
            return false;
        }
        self.phase = Phase::StartPulse;
        true
    }

    pub(crate) fn suspend(&mut self) {
        self.phase = Phase::Suspended;
    }
}
