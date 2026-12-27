//! Send a coherent change set in an idle poll. A late acknowledgement must
//! never advance the baseline to a value the radio has not seen.
use core::fmt::{self, Write};

use super::{Link, Phase, reply_deadline};
use crate::{Frame, Properties, Value, wire::Line};

/// Service and property IDs in transmission order.
pub type Fields = &'static [(u16, u16)];

/// State of the radio's view of an appliance. Keep one per session.
pub struct Reports<A> {
    confirmed: A,
    sent: Option<A>,
    event: Option<(u16, u16)>,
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
            // A downlink with no result leaves a slot for a pending event
            // or a changed property. Keep events until their own ACK arrives.
            Phase::AwaitDown { .. } => {
                self.event = self.event.or_else(|| state.take_event());
                if let Some((service, event)) = self.event {
                    let mut line = Line::new();
                    write!(line, "event_occured {service} {event}").ok()?;
                    link.phase = Phase::AwaitEvent {
                        deadline: reply_deadline(now_ms),
                    };
                    return Some(line.finish());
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
        let fields = state.report_fields();
        line.write_str("properties_changed")?;
        for &(s, p) in fields {
            if let Some(value) = self.changed(state, |a| a.read_numeric(s, p)) {
                write!(line, " {s} {p} ")?;
                line.value(value)?;
                any = true;
            }
        }
        Ok(any.then(|| line.finish()))
    }
}
