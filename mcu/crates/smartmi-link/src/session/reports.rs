//! Send a coherent change set in an idle poll. A late acknowledgement must
//! never advance the baseline to a value the radio has not seen.
use core::fmt::{self, Write};

use super::{Link, Phase, reply_deadline};
use crate::{Dialect, Event, Frame, Properties, Value, wire::Line};

/// The application supplies a stable field order for the whole session. Read-only telemetry
/// that is unavailable is omitted until a valid reading arrives.
pub enum Fields {
    /// Service and property IDs following `properties_changed`.
    Numeric(&'static [(u16, u16)]),
    /// Property names following `props`.
    Legacy(&'static [&'static str]),
}

/// State of the radio's view of an appliance. Keep one per session.
pub struct Reports<A> {
    confirmed: A,
    sent: Option<A>,
    // Every field the peer might have observed since its last timely ACK.
    // Replacing the sent snapshot alone would lose a correction on retry.
    unconfirmed: u64,
    event: Option<Event>,
}

impl<A: Properties> Reports<A> {
    /// Treat the initial settings as the baseline for subsequent changes.
    pub fn new(initial: &A) -> Self {
        Self {
            confirmed: initial.clone(),
            sent: None,
            unconfirmed: 0,
            event: None,
        }
    }

    /// Process one byte and use an empty downlink slot for change reporting.
    /// A busy radio always gets its command response first.
    pub fn receive(
        &mut self,
        link: &mut Link,
        byte: u8,
        now_ms: u64,
        state: &mut A,
    ) -> Option<Frame> {
        let before = link.phase;
        let reply = link.receive(byte, now_ms, state);
        if !matches!(link.phase, Phase::Poll { .. }) {
            return reply;
        }
        match before {
            // Only a valid, timely "ok" leaves AwaitReport for Poll.
            Phase::AwaitReport { .. } => {
                if let Some(sent) = self.sent.take() {
                    self.confirmed = sent;
                    self.unconfirmed = 0;
                }
            }
            Phase::AwaitEvent { .. } => self.event = None,
            // Only "down none" makes this transition.
            Phase::AwaitDown { .. } => {
                self.event = self.event.or_else(|| state.take_event());
                if let Some(Event::FanStalled) = self.event {
                    let line = match state.model().dialect() {
                        Dialect::Legacy => "event fault \"motor_stuck\"",
                        Dialect::Numeric => "event_occured 6 1 6 \"stuck\"",
                    };
                    link.phase = Phase::AwaitEvent {
                        deadline: reply_deadline(now_ms),
                    };
                    return Line::from_line(line);
                }
                let (report, pending) = self.changes(state).ok()??;
                self.unconfirmed = pending;
                self.sent = Some(state.clone());
                link.phase = Phase::AwaitReport {
                    deadline: reply_deadline(now_ms),
                };
                return Some(report);
            }
            _ => {}
        }
        reply
    }

    fn changed(
        &self,
        index: usize,
        current: &A,
        pending: &mut u64,
        read: impl Fn(&A) -> Result<Value, i32>,
    ) -> Option<Value> {
        let value = read(current).ok()?;
        // A lost ACK and a lost frame are indistinguishable. Keep sending
        // the latest value even when it returns to the confirmed baseline.
        // Longer lists can safely resend their tail while a report is pending.
        let bit = 1_u64.checked_shl(index as u32).unwrap_or(0);
        let retry = self.unconfirmed & bit != 0 || (bit == 0 && self.sent.is_some());
        if !retry && read(&self.confirmed) == Ok(value) {
            return None;
        }
        *pending |= bit;
        Some(value)
    }

    fn changes(&self, state: &A) -> Result<Option<(Frame, u64)>, fmt::Error> {
        // Only commit the new field mask if the whole frame fits.
        let mut pending = self.unconfirmed;
        let mut line = Line::new();
        let mut any = false;
        match state.report_fields() {
            Fields::Numeric(fields) => {
                line.write_str("properties_changed")?;
                for (index, &(s, p)) in fields.iter().enumerate() {
                    if let Some(value) =
                        self.changed(index, state, &mut pending, |a| a.read_numeric(s, p))
                    {
                        write!(line, " {s} {p} ")?;
                        line.value(value)?;
                        any = true;
                    }
                }
            }
            Fields::Legacy(fields) => {
                line.write_str("props")?;
                for (index, &name) in fields.iter().enumerate() {
                    if let Some(value) =
                        self.changed(index, state, &mut pending, |a| a.read_legacy(name))
                    {
                        write!(line, " {name} ")?;
                        line.value(value)?;
                        any = true;
                    }
                }
            }
        }
        Ok(any.then(|| (line.finish(), pending)))
    }
}
