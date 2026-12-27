//! Send a coherent change set in an idle poll. A late acknowledgement must
//! never advance the baseline to a value the radio has not seen.
use core::fmt::{self, Write};

use super::{Link, Phase, Query, reply_deadline};
use crate::{Frame, Properties, Value, wire::Line};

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
            include: &[],
            follow_up: None,
            event_first: true,
            idle_after_ms: None,
        }
    }
}

struct PendingEvent {
    service: u16,
    id: u16,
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

/// State of the radio's view of an appliance. Keep one per session.
pub struct Reports<A> {
    confirmed: A,
    sent: Option<A>,
    event: Option<PendingEvent>,
    follow_up: Option<FollowUp>,
    last_idle_check_ms: Option<u64>,
}

impl<A: Properties> Reports<A> {
    /// Treat the initial settings as the baseline for subsequent changes.
    pub fn new(initial: &A) -> Self {
        Self {
            confirmed: initial.clone(),
            sent: None,
            event: None,
            follow_up: None,
            last_idle_check_ms: None,
        }
    }

    /// Drive scheduled traffic, including reports that can use idle time between polls.
    pub fn poll(&mut self, link: &mut Link, now_ms: u64, state: &mut A) -> Option<Frame> {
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
        if link.ready_for_report() && self.last_idle_check_ms != Some(now_ms) {
            self.last_idle_check_ms = Some(now_ms);
            let plan = state.report_plan(&self.confirmed)?;
            if plan.idle_after_ms.is_some() {
                return self.send_pending(link, now_ms, state, &plan);
            }
        }
        None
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
            self.follow_up = None;
            state.take_event();
            return reply;
        };
        match before {
            // Only a valid, timely "ok" leaves AwaitReport for Poll.
            Phase::AwaitReport { .. } => {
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
                return self.send_pending(link, now_ms, state, &plan);
            }
            Phase::AwaitResult { .. } => {
                if let Some(follow_up) = &mut self.follow_up {
                    follow_up.downlink_complete(now_ms);
                }
            }
            Phase::AwaitQuery {
                query: Query::Network,
                ..
            } if plan.idle_after_ms.is_some() => {
                return self.send_pending(link, now_ms, state, &plan);
            }
            _ => {}
        }
        reply
    }

    fn send_pending(
        &mut self,
        link: &mut Link,
        now_ms: u64,
        state: &mut A,
        plan: &ReportPlan,
    ) -> Option<Frame> {
        if self.event.is_none() {
            self.event = state.take_event().map(|(service, id)| PendingEvent {
                service,
                id,
                report_attempted: false,
            });
        }
        if self
            .event
            .as_ref()
            .is_some_and(|event| plan.event_first || event.report_attempted)
        {
            return self.send_event(link, now_ms);
        }
        if self.event.is_some()
            && !plan
                .fields
                .iter()
                .any(|&(s, p)| self.change_value(state, plan, s, p).is_some())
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
    fn send_primary(
        &mut self,
        link: &mut Link,
        now_ms: u64,
        state: &A,
        plan: &ReportPlan,
    ) -> Option<Frame> {
        if plan.idle_after_ms.is_some_and(|at| now_ms < at) {
            return None;
        }
        if let Some(event) = &mut self.event {
            // A missing report acknowledgement must not delay the event again.
            event.report_attempted = true;
        }
        let report =
            Self::encode(plan.fields, |s, p| self.change_value(state, plan, s, p)).ok()??;
        self.follow_up = plan.follow_up.map(|plan| FollowUp {
            plan,
            state: FollowUpState::AwaitPrimary,
        });
        self.sent = Some(state.clone());
        link.phase = Phase::AwaitReport {
            deadline: reply_deadline(now_ms),
        };
        Some(report)
    }

    fn send_event(&mut self, link: &mut Link, now_ms: u64) -> Option<Frame> {
        let event = self.event.as_mut()?;
        let mut line = Line::new();
        write!(line, "event_occured {} {}", event.service, event.id).ok()?;
        link.phase = Phase::AwaitEvent {
            deadline: reply_deadline(now_ms),
        };
        event.report_attempted = false;
        Some(line.finish())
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

    fn send_follow_up(&mut self, link: &mut Link, now_ms: u64) -> Option<Frame> {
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
        let report = Self::encode(follow_up.plan.fields, |s, p| {
            self.confirmed.report_value(s, p).ok()
        })
        .ok()??;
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

    fn confirm_follow_up(&mut self, link: &mut Link) {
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

    fn change_value(&self, state: &A, plan: &ReportPlan, s: u16, p: u16) -> Option<Value> {
        if plan
            .follow_up
            .is_some_and(|follow_up| follow_up.fields.contains(&(s, p)))
        {
            None
        } else if plan.include.contains(&(s, p)) {
            state.report_value(s, p).ok()
        } else {
            self.changed(state, |a| a.report_value(s, p))
        }
    }

    fn encode(
        fields: Fields,
        read: impl Fn(u16, u16) -> Option<Value>,
    ) -> Result<Option<Frame>, fmt::Error> {
        let mut values = fields
            .iter()
            .filter_map(|&(s, p)| read(s, p).map(|v| (s, p, v)));
        let Some(first) = values.next() else {
            return Ok(None);
        };
        let mut line = Line::new();
        line.write_str("properties_changed")?;
        for (s, p, value) in core::iter::once(first).chain(values) {
            write!(line, " {s} {p} ")?;
            line.value(value)?;
        }
        Ok(Some(line.finish()))
    }
}
