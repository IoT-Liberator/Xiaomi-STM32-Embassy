//! Send a coherent change set in an idle poll. A late acknowledgement must
//! never advance the baseline to a value the radio has not seen.
use core::fmt::{self, Write};

use super::{Link, Phase, reply_deadline};
use crate::{Dialect, Event, Frame, Properties, Value, wire::Line};

/// The application selects fields and their wire order. Read-only telemetry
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
    event: Option<Event>,
}

impl<A: Properties> Reports<A> {
    /// Treat the initial settings as the baseline for subsequent changes.
    pub fn new(initial: &A) -> Self {
        Self {
            confirmed: initial.clone(),
            sent: None,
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
                let report = self.changes(state).ok()??;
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

    fn changed(&self, current: &A, read: impl Fn(&A) -> Result<Value, i32>) -> Option<Value> {
        let value = read(current).ok()?;
        // If a report timed out, either endpoint may have the newer value.
        // Include a change back to the old value in that case as well.
        (read(&self.confirmed) != Ok(value)
            || self
                .sent
                .as_ref()
                .is_some_and(|sent| read(sent) != Ok(value)))
        .then_some(value)
    }

    fn changes(&self, state: &A) -> Result<Option<Frame>, fmt::Error> {
        let mut line = Line::new();
        let mut any = false;
        match state.report_fields() {
            Fields::Numeric(fields) => {
                line.write_str("properties_changed")?;
                for &(s, p) in fields {
                    if let Some(value) = self.changed(state, |a| a.read_numeric(s, p)) {
                        write!(line, " {s} {p} ")?;
                        line.value(value)?;
                        any = true;
                    }
                }
            }
            Fields::Legacy(fields) => {
                line.write_str("props")?;
                for &name in fields {
                    if let Some(value) = self.changed(state, |a| a.read_legacy(name)) {
                        write!(line, " {name} ")?;
                        line.value(value)?;
                        any = true;
                    }
                }
            }
        }
        Ok(any.then(|| line.finish()))
    }
}
