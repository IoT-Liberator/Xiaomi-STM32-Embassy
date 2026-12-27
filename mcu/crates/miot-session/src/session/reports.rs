//! Send a coherent change set in an idle poll. A late acknowledgement must
//! never advance the baseline to a value the radio has not seen.
use core::fmt::{self, Write};

use super::{Link, Phase, reply_deadline};
use crate::{Frame, Properties, Value, wire::Line};

/// Service and property IDs in transmission order.
pub type Fields = &'static [(u16, u16)];

/// How an application groups changes during one idle downlink slot.
pub struct ReportPlan {
    /// Properties to inspect, in wire order.
    pub fields: Fields,
    /// Send these members even when equal to the acknowledged value.
    pub include: Fields,
    /// Send this separate group after the first frame is acknowledged.
    pub follow_up: Fields,
    /// Prioritize an event over a simultaneous property change. Otherwise,
    /// give a property change one attempt before each event send.
    pub event_first: bool,
}

impl ReportPlan {
    /// Default to a single frame of changed properties, after any event.
    pub fn changes(fields: Fields) -> Self {
        Self {
            fields,
            include: &[],
            follow_up: &[],
            event_first: true,
        }
    }
}

struct PendingEvent {
    service: u16,
    id: u16,
    report_attempted: bool,
}

/// State of the radio's view of an appliance. Keep one per session.
pub struct Reports<A> {
    confirmed: A,
    sent: Option<A>,
    event: Option<PendingEvent>,
    follow_up: Fields,
}

impl<A: Properties> Reports<A> {
    /// Treat the initial settings as the baseline for subsequent changes.
    pub fn new(initial: &A) -> Self {
        Self {
            confirmed: initial.clone(),
            sent: None,
            event: None,
            follow_up: &[],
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
        let Some(plan) = state.report_plan(&self.confirmed) else {
            self.event = None;
            self.sent = None;
            self.follow_up = &[];
            state.take_event();
            return reply;
        };
        match before {
            // Only a valid, timely "ok" leaves AwaitReport for Poll.
            Phase::AwaitReport { .. } => {
                if let Some(sent) = self.sent.take() {
                    self.confirmed = sent;
                    return self.send_follow_up(link, now_ms);
                }
                self.follow_up = &[];
            }
            Phase::AwaitEvent { .. } => self.event = None,
            // A downlink with no result leaves a slot for a pending event
            // or a changed property. Keep events until their own ACK arrives.
            Phase::AwaitDown { .. } => {
                if self.event.is_none() {
                    self.event = state.take_event().map(|(service, id)| PendingEvent {
                        service,
                        id,
                        report_attempted: false,
                    });
                }
                let report = self.changes(state, &plan);
                if let Some(event) = &mut self.event {
                    if plan.event_first || event.report_attempted || !matches!(report, Ok(Some(_)))
                    {
                        let mut line = Line::new();
                        write!(line, "event_occured {} {}", event.service, event.id).ok()?;
                        link.phase = Phase::AwaitEvent {
                            deadline: reply_deadline(now_ms),
                        };
                        event.report_attempted = false;
                        return Some(line.finish());
                    }
                    // A missing report acknowledgement must not delay the event again.
                    event.report_attempted = true;
                }
                let Some(report) = report.ok()? else {
                    // A follow-up whose ACK timed out remains due unless
                    // a newer change replaced it.
                    return self.send_follow_up(link, now_ms);
                };
                self.follow_up = plan.follow_up;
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

    fn send_follow_up(&self, link: &mut Link, now_ms: u64) -> Option<Frame> {
        if self.follow_up.is_empty() || self.sent.is_some() {
            return None;
        }
        let report = Self::encode(self.follow_up, |s, p| {
            self.confirmed.report_value(s, p).ok()
        })
        .ok()??;
        link.phase = Phase::AwaitReport {
            deadline: reply_deadline(now_ms),
        };
        Some(report)
    }

    fn changes(&self, state: &A, plan: &ReportPlan) -> Result<Option<Frame>, fmt::Error> {
        Self::encode(plan.fields, |s, p| {
            if plan.include.contains(&(s, p)) {
                state.report_value(s, p).ok()
            } else {
                self.changed(state, |a| a.report_value(s, p))
            }
        })
    }

    fn encode(
        fields: Fields,
        read: impl Fn(u16, u16) -> Option<Value>,
    ) -> Result<Option<Frame>, fmt::Error> {
        let mut line = Line::new();
        let mut any = false;
        line.write_str("properties_changed")?;
        for &(s, p) in fields {
            if let Some(value) = read(s, p) {
                write!(line, " {s} {p} ")?;
                line.value(value)?;
                any = true;
            }
        }
        Ok(any.then(|| line.finish()))
    }
}
