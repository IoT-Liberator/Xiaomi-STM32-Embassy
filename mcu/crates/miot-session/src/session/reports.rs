//! Delivery::send_primary uses the endpoint's changes for ReportPolicy::Endpoint
//! or encodes the ordered fields of a Numeric plan. Delivery::receive advances
//! the confirmed snapshot and clears only the transmitted field bits on a timely
//! report acknowledgement. A late reply cannot confirm a newer value.
use core::fmt::Write;

use super::{Endpoint, Phase, Query, Session, reply_deadline};
use crate::{Frame, Value, wire::Line};

/// Service and property IDs in transmission order.
pub type Fields = &'static [(u16, u16)];

/// When a follow-up group becomes eligible after the primary report is acknowledged.
#[derive(Clone, Copy)]
pub enum FollowUpTiming {
    /// Delay in milliseconds from the primary acknowledgement.
    AfterAck(u64),
    /// Delay in milliseconds from the next completed downlink exchange.
    AfterDownlink(u64),
}

/// Confirm a group sent near a poll with one additional, acknowledged report.
#[derive(Clone, Copy)]
pub struct PollConfirmation {
    /// Maximum elapsed milliseconds from the poll to the first group.
    pub overlap_ms: u64,
    /// Milliseconds between the first group and the confirmation.
    pub interval_ms: u64,
}

/// A separate group with timing independent of the primary property frame.
#[derive(Clone, Copy)]
pub struct FollowUpPlan {
    /// Members of the follow-up in wire order.
    pub fields: Fields,
    /// When to publish the group.
    pub timing: FollowUpTiming,
    /// Optional confirmation of a group sent near a command poll.
    pub confirmation: Option<PollConfirmation>,
}

/// How an application groups changes during one idle downlink slot.
pub struct ReportPlan {
    /// Properties to inspect, in wire order.
    pub fields: Fields,
    /// Index of the first listed field in the session's ACK bitmap.
    /// Keep the offset when a disabled prefix is omitted from the wire.
    pub field_offset: u8,
    /// Reannounce this many trailing fields after their data source changes.
    pub refresh_tail: u8,
    /// Send these members even when equal to the acknowledged value.
    pub include: Fields,
    /// Send a separate group after the first frame is acknowledged.
    pub follow_up: Option<FollowUpPlan>,
    /// Prioritize an event over a simultaneous property change. Otherwise,
    /// give a property change one attempt before each event send.
    pub event_first: bool,
    /// Earliest property report in an idle session. None uses an empty downlink slot.
    pub idle_after_ms: Option<u64>,
}

impl ReportPlan {
    /// Default to a single frame of changed properties, after any event.
    pub fn changes(fields: Fields) -> Self {
        Self {
            fields,
            field_offset: 0,
            refresh_tail: 0,
            include: &[],
            follow_up: None,
            event_first: true,
            idle_after_ms: None,
        }
    }
}

/// How the endpoint produces unsolicited reports.
pub enum ReportPolicy {
    /// Let the endpoint format changes in its own dialect after any queued event.
    Endpoint,
    /// Use the common numeric encoder with a schedule for groups and events.
    Numeric(ReportPlan),
    /// Suppress unsolicited frames, including queued events.
    Suppressed,
}

struct PendingEvent<E> {
    event: E,
    report_attempted: bool,
}

enum FollowUpState {
    AwaitPrimary,
    AwaitDownlink {
        delay_ms: u64,
    },
    Due {
        at_ms: u64,
        confirmation: bool,
    },
    Sent {
        refresh_at_ms: Option<u64>,
        confirmation: bool,
    },
}

struct FollowUp {
    plan: FollowUpPlan,
    fields: Fields,
    field_offset: u8,
    state: FollowUpState,
}

impl FollowUp {
    fn primary_confirmed(&mut self, now_ms: u64) {
        self.state = match self.plan.timing {
            FollowUpTiming::AfterAck(delay_ms) => FollowUpState::Due {
                at_ms: now_ms.saturating_add(delay_ms),
                confirmation: false,
            },
            FollowUpTiming::AfterDownlink(delay_ms) => FollowUpState::AwaitDownlink { delay_ms },
        };
    }

    fn downlink_complete(&mut self, now_ms: u64) {
        if let FollowUpState::AwaitDownlink { delay_ms } = self.state {
            self.state = FollowUpState::Due {
                at_ms: now_ms.saturating_add(delay_ms),
                confirmation: false,
            };
        }
    }

    fn confirmation_due(&self, now_ms: u64) -> bool {
        matches!(self.state, FollowUpState::Due { at_ms, confirmation: true } if now_ms >= at_ms)
    }
}

/// Numeric property changes and service/event pairs.
pub type Reports<A> = Delivery<A, (u16, u16)>;

/// State of the radio's view of an appliance. Keep one per session.
pub struct Delivery<A, E> {
    confirmed: A,
    sent: Option<A>,
    // Until acknowledged, a value may need correction even if it equals
    // the baseline. Retain the union of fields across consecutive losses.
    unconfirmed: u64,
    sent_fields: u64,
    event: Option<PendingEvent<E>>,
    follow_up: Option<FollowUp>,
    last_idle_check_ms: Option<u64>,
}

impl<A: Clone, E: Copy> Delivery<A, E> {
    /// Treat the initial settings as the baseline for subsequent changes.
    pub fn new(initial: &A) -> Self {
        Self {
            confirmed: initial.clone(),
            sent: None,
            unconfirmed: 0,
            sent_fields: 0,
            event: None,
            follow_up: None,
            last_idle_check_ms: None,
        }
    }

    /// Merge one untouched boot preference into the initial report state.
    /// An acknowledgement of an older snapshot must preserve the same
    /// baseline. Keep events, pending fields and accepted live changes.
    pub fn restore_baseline(&mut self, restore: impl Fn(&mut A)) {
        restore(&mut self.confirmed);
        if let Some(sent) = &mut self.sent {
            restore(sent);
        }
    }

    /// Drive scheduled traffic, including reports that can use idle time between polls.
    // A report may need a full TX buffer. Its scratch space must be
    // released before handling another incoming command on small stacks.
    #[inline(never)]
    pub fn poll<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
        now_ms: u64,
        state: &mut A,
    ) -> Option<Frame> {
        if link.ready_for_report()
            && self
                .follow_up
                .as_ref()
                .is_some_and(|f| f.confirmation_due(now_ms))
        {
            return self.send_follow_up(link, now_ms);
        }
        if let Some(frame) = link.poll(now_ms) {
            return Some(frame);
        }
        if link.ready_for_report()
            && self.last_idle_check_ms != Some(now_ms)
            && link.profile.owns(state)
        {
            self.last_idle_check_ms = Some(now_ms);
            if let ReportPolicy::Numeric(plan) = P::report_policy(state, &self.confirmed)
                && plan.idle_after_ms.is_some()
            {
                return self.send_pending(link, now_ms, state, Some(&plan));
            }
        }
        None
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
        self.receive_with(link, byte, now_ms, state, P::respond)
    }

    /// Use the same poll, identity and acknowledgement rules when the
    /// command handler additionally owns state outside report snapshots.
    pub fn receive_with<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
        byte: u8,
        now_ms: u64,
        state: &mut A,
        respond: impl FnOnce(P, &mut A, &str, &str) -> Option<Frame>,
    ) -> Option<Frame> {
        let before = link.phase;
        let reply = link.receive_with(byte, now_ms, state, respond);
        if !matches!(link.phase, Phase::Poll { .. }) {
            return reply;
        }
        let policy = P::report_policy(state, &self.confirmed);
        let plan = match &policy {
            ReportPolicy::Endpoint => None,
            ReportPolicy::Numeric(plan) => Some(plan),
            ReportPolicy::Suppressed => {
                self.event = None;
                self.sent = None;
                self.follow_up = None;
                P::take_event(state);
                return reply;
            }
        };
        match before {
            // Only a valid, timely "ok" leaves AwaitReport for Poll.
            Phase::AwaitReport { .. } => {
                self.unconfirmed &= !core::mem::take(&mut self.sent_fields);
                if let Some(sent) = self.sent.take() {
                    self.confirmed = sent;
                    if let Some(follow_up) = &mut self.follow_up {
                        follow_up.primary_confirmed(now_ms);
                    }
                    return self.send_follow_up(link, now_ms);
                }
                self.confirm_follow_up(link);
            }
            Phase::AwaitEvent { .. } => self.event = None,
            Phase::AwaitDown { .. } => {
                if let Some(follow_up) = &mut self.follow_up {
                    follow_up.downlink_complete(now_ms);
                }
                return self.send_pending(link, now_ms, state, plan);
            }
            Phase::AwaitResult { .. } => {
                if let Some(follow_up) = &mut self.follow_up {
                    follow_up.downlink_complete(now_ms);
                }
            }
            Phase::AwaitQuery {
                query: Query::Network,
                ..
            } if plan.is_some_and(|plan| plan.idle_after_ms.is_some()) => {
                return self.send_pending(link, now_ms, state, plan);
            }
            _ => {}
        }
        reply
    }

    fn send_pending<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
        now_ms: u64,
        state: &mut A,
        plan: Option<&ReportPlan>,
    ) -> Option<Frame> {
        if self.event.is_none() {
            self.event = P::take_event(state).map(|event| PendingEvent {
                event,
                report_attempted: false,
            });
        }
        if self
            .event
            .as_ref()
            .is_some_and(|event| plan.is_none_or(|plan| plan.event_first) || event.report_attempted)
        {
            return self.send_event(link, now_ms);
        }
        if let Some(plan) = plan
            && self.event.is_some()
            && !plan
                .fields
                .iter()
                .enumerate()
                .any(|(index, &(s, p))| self.change_value::<P>(state, plan, index, s, p).is_some())
        {
            return self.send_event(link, now_ms);
        }
        if self.sent.is_none() && self.follow_up.is_some() {
            return self.send_follow_up(link, now_ms);
        }
        self.send_primary(link, now_ms, state, plan)
    }

    // Keep the frame for a new change out of the follow-up call stack on small MCUs.
    #[inline(never)]
    fn send_primary<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
        now_ms: u64,
        state: &A,
        plan: Option<&ReportPlan>,
    ) -> Option<Frame> {
        if plan
            .and_then(|plan| plan.idle_after_ms)
            .is_some_and(|at| now_ms < at)
        {
            return None;
        }
        if let Some(event) = &mut self.event {
            // A missing report acknowledgement must not delay the event again.
            event.report_attempted = true;
        }
        let previous = self.unconfirmed;
        let previous_sent = core::mem::take(&mut self.sent_fields);
        let report = if let Some(plan) = plan {
            Self::encode(plan.fields, |index, s, p| {
                let value = self.change_value::<P>(state, plan, index, s, p)?;
                self.record_field(index + usize::from(plan.field_offset));
                Some(value)
            })
        } else {
            P::changes(state, self)
        };
        let Some(report) = report else {
            // An unformattable frame never reached the radio.
            self.unconfirmed = previous;
            self.sent_fields = previous_sent;
            return None;
        };
        self.follow_up = plan.and_then(|plan| {
            Some(FollowUp {
                plan: plan.follow_up?,
                fields: plan.fields,
                field_offset: plan.field_offset,
                state: FollowUpState::AwaitPrimary,
            })
        });
        self.sent = Some(state.clone());
        link.phase = Phase::AwaitReport {
            deadline: reply_deadline(now_ms),
        };
        Some(report)
    }

    fn send_event<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
        now_ms: u64,
    ) -> Option<Frame> {
        let event = self.event.as_mut()?;
        let frame = link.profile.event(event.event)?;
        link.phase = Phase::AwaitEvent {
            deadline: reply_deadline(now_ms),
        };
        event.report_attempted = false;
        Some(frame)
    }

    /// Return and remember a field when the radio might have another value.
    /// Use the same field order throughout a session, including unavailable fields.
    pub fn changed(
        &mut self,
        index: usize,
        current: &A,
        read: impl Fn(&A) -> Result<Value, i32>,
    ) -> Option<Value> {
        let value = self.changed_value(index, current, read)?;
        self.record_field(index);
        Some(value)
    }

    fn changed_value(
        &self,
        index: usize,
        current: &A,
        read: impl Fn(&A) -> Result<Value, i32>,
    ) -> Option<Value> {
        let value = read(current).ok()?;
        let bit = field_bit(index);
        // Current lists fit. For longer lists, conservatively retransmit
        // entries beyond the bitmap whenever a report is still outstanding.
        let pending = self.unconfirmed & bit != 0 || (bit == 0 && self.sent.is_some());
        let same = read(&self.confirmed).is_ok_and(|prior| value.same_report(prior));
        (pending || !same).then_some(value)
    }

    fn record_field(&mut self, index: usize) {
        let bit = field_bit(index);
        self.unconfirmed |= bit;
        self.sent_fields |= bit;
    }

    /// Format numeric changes in the application-defined field order.
    pub fn numeric_changes(
        &mut self,
        state: &A,
        fields: Fields,
        read: impl Fn(&A, u16, u16) -> Result<Value, i32>,
    ) -> Option<Frame> {
        Self::encode(fields, |index, s, p| {
            self.changed(index, state, |a| read(a, s, p))
        })
    }

    fn send_follow_up<P: Endpoint<A, Event = E>>(
        &mut self,
        link: &mut Session<P>,
        now_ms: u64,
    ) -> Option<Frame> {
        let follow_up = self.follow_up.as_mut()?;
        let overlap = |policy: PollConfirmation| {
            link.last_poll_at_ms
                .is_some_and(|at| now_ms.saturating_sub(at) <= policy.overlap_ms)
        };
        let (confirmation, refresh) = match follow_up.state {
            FollowUpState::Due {
                at_ms,
                confirmation,
            } if now_ms >= at_ms => (
                confirmation,
                !confirmation && follow_up.plan.confirmation.is_some_and(overlap),
            ),
            FollowUpState::Sent {
                refresh_at_ms,
                confirmation,
            } => (confirmation, refresh_at_ms.is_some()),
            _ => return None,
        };
        let mut sent_fields = 0;
        let report = Self::encode(follow_up.plan.fields, |_, s, p| {
            let value = P::report_value(&self.confirmed, s, p).ok()?;
            if let Some(index) = follow_up.fields.iter().position(|&field| field == (s, p)) {
                sent_fields |= field_bit(index + usize::from(follow_up.field_offset));
            }
            Some(value)
        })?;
        self.unconfirmed |= sent_fields;
        self.sent_fields = sent_fields;
        let refresh_at_ms = follow_up
            .plan
            .confirmation
            .filter(|_| refresh)
            .map(|policy| now_ms.saturating_add(policy.interval_ms));
        follow_up.state = FollowUpState::Sent {
            refresh_at_ms,
            confirmation,
        };
        link.phase = Phase::AwaitReport {
            deadline: reply_deadline(now_ms),
        };
        Some(report)
    }

    fn confirm_follow_up<P>(&mut self, link: &mut Session<P>) {
        if let Some(follow_up) = &mut self.follow_up
            && let FollowUpState::Sent {
                refresh_at_ms: Some(at_ms),
                ..
            } = follow_up.state
        {
            follow_up.state = FollowUpState::Due {
                at_ms,
                confirmation: true,
            };
            if let Phase::Poll { at } = &mut link.phase {
                *at = (*at).max(at_ms);
            }
        } else {
            self.follow_up = None;
        }
    }

    fn change_value<P: Endpoint<A, Event = E>>(
        &self,
        state: &A,
        plan: &ReportPlan,
        index: usize,
        s: u16,
        p: u16,
    ) -> Option<Value> {
        if plan
            .follow_up
            .is_some_and(|follow_up| follow_up.fields.contains(&(s, p)))
        {
            None
        } else if plan.include.contains(&(s, p))
            || plan.fields.len() - index <= usize::from(plan.refresh_tail)
        {
            P::report_value(state, s, p).ok()
        } else {
            self.changed_value(index + usize::from(plan.field_offset), state, |a| {
                P::report_value(a, s, p)
            })
        }
    }

    fn encode(
        fields: Fields,
        mut read: impl FnMut(usize, u16, u16) -> Option<Value>,
    ) -> Option<Frame> {
        let mut line = Line::new();
        let mut changed = false;
        for (index, &(s, p)) in fields.iter().enumerate() {
            let Some(value) = read(index, s, p) else {
                continue;
            };
            if !changed {
                line.write_str("properties_changed").ok()?;
                changed = true;
            }
            line.address(s, p).ok()?;
            line.write_str(" ").ok()?;
            line.value(value).ok()?;
        }
        if changed { Some(line.finish()) } else { None }
    }
}

fn field_bit(index: usize) -> u64 {
    1_u64.checked_shl(index as u32).unwrap_or(0)
}
