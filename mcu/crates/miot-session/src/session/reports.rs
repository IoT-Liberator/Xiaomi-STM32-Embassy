//! Send a coherent change set in an idle poll. A late acknowledgement must
//! never advance the baseline to a value the radio has not seen.
use core::fmt::Write;

use super::{Endpoint, Phase, Session, reply_deadline};
use crate::{Frame, Value, wire::Line};

/// Service and property IDs in transmission order.
pub type Fields = &'static [(u16, u16)];

/// Numeric property changes and service/event pairs.
pub type Reports<A> = Delivery<A, (u16, u16)>;

/// State of the radio's view of an appliance. Keep one per session.
pub struct Delivery<A, E> {
    confirmed: A,
    sent: Option<A>,
    // A correction back to the baseline also needs an ACK. Keep the union
    // of fields sent since the last ACK, including through multiple losses.
    unconfirmed: u64,
    event: Option<E>,
}

impl<A: Clone, E: Copy> Delivery<A, E> {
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
    pub fn receive<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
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
            // A downlink with no result leaves a slot for a pending event
            // or a changed property. Keep events until their own ACK arrives.
            Phase::AwaitDown { .. } => {
                self.event = self.event.or_else(|| P::take_event(state));
                if let Some(event) = self.event {
                    let frame = link.profile.event(event)?;
                    link.phase = Phase::AwaitEvent {
                        deadline: reply_deadline(now_ms),
                    };
                    return Some(frame);
                }
                let previous = self.unconfirmed;
                let Some(report) = P::changes(state, self) else {
                    // A report that could not be formatted never left the MCU.
                    self.unconfirmed = previous;
                    return None;
                };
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

    /// Return and remember a field when the radio might have another value.
    /// Use the same field order throughout a session, including unavailable fields.
    pub fn changed(
        &mut self,
        index: usize,
        current: &A,
        read: impl Fn(&A) -> Result<Value, i32>,
    ) -> Option<Value> {
        let value = read(current).ok()?;
        // All current lists fit. For longer lists, conservatively retransmit
        // entries beyond the bitmap whenever a report is still outstanding.
        let bit = 1_u64.checked_shl(index as u32).unwrap_or(0);
        let pending = self.unconfirmed & bit != 0 || (bit == 0 && self.sent.is_some());
        if !pending && read(&self.confirmed) == Ok(value) {
            return None;
        }
        self.unconfirmed |= bit;
        Some(value)
    }

    /// Format numeric changes in the application-defined field order.
    pub fn numeric_changes(
        &mut self,
        state: &A,
        fields: Fields,
        read: impl Fn(&A, u16, u16) -> Result<Value, i32>,
    ) -> Option<Frame> {
        let mut line = Line::new();
        let mut any = false;
        line.write_str("properties_changed").ok()?;
        for (index, &(s, p)) in fields.iter().enumerate() {
            if let Some(value) = self.changed(index, state, |a| read(a, s, p)) {
                write!(line, " {s} {p} ").ok()?;
                line.value(value).ok()?;
                any = true;
            }
        }
        any.then(|| line.finish())
    }
}
