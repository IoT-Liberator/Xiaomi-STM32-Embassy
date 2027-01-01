mod queries;
mod reports;
use queries::Queries;
pub use queries::{MetadataCadence, Query, Schedule, StartupPoll};

use crate::wire::Line;
use crate::{Announcement, Frame, Identity, Value};
pub use reports::{
    Delivery, Fields, FollowUpPlan, FollowUpTiming, PollConfirmation, ReportPlan, ReportPolicy,
    Reports,
};

/// A protocol's startup sequence and identity policy.
pub trait Handshake: Copy {
    /// Ordered, individually acknowledged announcements.
    const DEFAULT_ORDER: &'static [Announcement] = &[
        Announcement::Model,
        Announcement::Version,
        Announcement::Ble,
    ];
    /// Exchange network state with the host after startup and on changes.
    const NETWORK: bool = false;

    /// A profile may use a shorter sequence or a different order.
    fn announcements(self) -> &'static [Announcement] {
        Self::DEFAULT_ORDER
    }

    /// Format one announcement, including its carriage return.
    fn announce(self, field: Announcement) -> Option<Frame>;
}

/// Protocol-specific command and notification handling. The session owns
/// the deadlines and ACKs, so an endpoint never advances them on its own.
pub trait Endpoint<A>: Handshake {
    /// Retained until a timely ACK.
    type Event: Copy;

    /// Reject a command for a different appliance.
    fn owns(self, unit: &A) -> bool;

    /// Timely, addressed response to a poll.
    fn downlink(self, _unit: &mut A, _now_ms: u64) {}

    /// Update the host network state for protocols that request it.
    fn set_cloud(self, _unit: &mut A, _connected: bool) {}

    /// Record the country code returned by a scheduled metadata query.
    fn set_country(self, _unit: &mut A, _country: &str) {}

    /// Respond to a solicited command. The full line is available for numeric parsing.
    fn respond(self, unit: &mut A, line: &str, command: &str) -> Option<Frame>;

    /// Consume the next event when there is space to retain it.
    fn take_event(unit: &mut A) -> Option<Self::Event>;

    /// Encode the pending event for this protocol.
    fn event(self, event: Self::Event) -> Option<Frame>;

    /// Select how reports are produced for the current state.
    fn report_policy(_unit: &A, _confirmed: &A) -> ReportPolicy {
        ReportPolicy::Endpoint
    }

    /// Read a value for a scheduled numeric report.
    fn report_value(_unit: &A, _siid: u16, _piid: u16) -> Result<Value, i32> {
        Err(crate::code::NOT_FOUND)
    }

    /// Format an endpoint-specific report relative to the acknowledged baseline.
    fn changes(unit: &A, history: &mut Delivery<A, Self::Event>) -> Option<Frame>;
}

#[derive(Clone, Copy)]
enum Phase {
    AwaitIdentity {
        sent: usize,
        deadline: u64,
    },
    Poll {
        at: u64,
    },
    AwaitDown {
        deadline: u64,
    },
    #[cfg(feature = "delegated")]
    AwaitDelegated {
        deadline: u64,
    },
    AwaitResult {
        deadline: u64,
    },
    AwaitQuery {
        query: Query,
        deadline: u64,
        poll_at: Option<u64>,
    },
    AwaitEvent {
        deadline: u64,
    },
    AwaitReport {
        deadline: u64,
    },
}

/// Standard numeric session with a network query after identity.
pub type Link = Session<Identity>;

/// MCU side of a UART session. A bare command cannot change state before a `get_down` poll.
/// The caller supplies monotonic milliseconds and handles transmission of returned frames.
pub struct Session<P> {
    profile: P,
    phase: Phase,
    identity_started: bool,
    startup_poll_at_ms: u64,
    last_poll_at_ms: Option<u64>,
    queries: Queries,
    line: [u8; miio_device::LINE_MAX + 1],
    tx: core::ops::Range<usize>,
    len: usize,
    discard_line: bool,
}

impl<P: Handshake> Session<P> {
    /// One identity for the life of the connection.
    pub const fn new(profile: P) -> Self {
        Self::with_schedule(profile, Schedule::BASIC)
    }

    /// Use the selected radio's metadata requests and poll intervals.
    pub const fn with_schedule(profile: P, schedule: Schedule) -> Self {
        Self {
            queries: Queries::new(schedule),
            profile,
            phase: Phase::Poll { at: 0 },
            identity_started: false,
            startup_poll_at_ms: match schedule.startup_poll {
                Some(poll) => poll.first_ms,
                None => u64::MAX,
            },
            last_poll_at_ms: None,
            line: [0; miio_device::LINE_MAX + 1],
            tx: 0..0,
            len: 0,
            discard_line: false,
        }
    }

    /// Half-duplex adapters may store the next reply in the consumed
    /// receive buffer. Finish transmitting before another poll or receive.
    pub fn queue_reply(&mut self, frame: &Frame) {
        debug_assert!(self.tx.is_empty());
        debug_assert_eq!(self.len, 0);
        let bytes = frame.as_bytes();
        self.line[..bytes.len()].copy_from_slice(bytes);
        self.tx = 0..bytes.len();
    }

    /// Offer one byte to the UART. Backpressure retains that byte. True
    /// means this visit belongs to TX, even for the final carriage return.
    pub fn transmitting(&mut self, send: impl FnOnce(u8) -> bool) -> bool {
        if self.tx.is_empty() {
            return false;
        }
        if send(self.line[self.tx.start]) {
            self.tx.start += 1;
        }
        true
    }

    /// Advance the transmit side, including timeouts for an unanswered exchange.
    pub fn poll(&mut self, now_ms: u64) -> Option<Frame> {
        match self.phase {
            Phase::AwaitIdentity { sent, deadline } if now_ms >= deadline => {
                self.announce(sent, now_ms)
            }
            Phase::Poll { at } if now_ms >= at => self.next_query(now_ms),
            Phase::Poll { .. }
                if self.identity_started
                    && self.queries.schedule.startup.is_empty()
                    && self.queries.schedule.metadata.is_some() =>
            {
                let query = self.queries.periodic(now_ms, P::NETWORK)?;
                self.query(query, now_ms)
            }
            #[cfg(feature = "delegated")]
            Phase::AwaitDelegated { deadline } if now_ms >= deadline => self.next_query(now_ms),
            Phase::AwaitDown { deadline }
            | Phase::AwaitQuery { deadline, .. }
            | Phase::AwaitEvent { deadline }
            | Phase::AwaitResult { deadline }
            | Phase::AwaitReport { deadline }
                if now_ms >= deadline =>
            {
                self.next_query(now_ms)
            }
            _ => None,
        }
    }

    /// Whether a complete command can still be accepted in the current poll slot.
    #[cfg(feature = "delegated")]
    pub fn awaiting_downlink(&self, now_ms: u64) -> bool {
        matches!(self.phase, Phase::AwaitDown { deadline } if now_ms < deadline)
    }

    /// The identified peer can receive an extension line while the same
    /// scheduler is idle. Such a line owns the next ACK slot.
    #[cfg(feature = "delegated")]
    pub fn offer_delegated(
        &mut self,
        now_ms: u64,
        offer: impl FnOnce() -> Option<Frame>,
    ) -> Option<Frame> {
        if !self.ready_for_report() {
            return None;
        }
        let frame = offer()?;
        self.phase = Phase::AwaitDelegated {
            deadline: reply_deadline(now_ms),
        };
        Some(frame)
    }

    /// Whether input belongs to the delegated line's ACK slot.
    #[cfg(feature = "delegated")]
    pub fn awaiting_delegated(&self, now_ms: u64) -> bool {
        matches!(self.phase, Phase::AwaitDelegated { deadline } if now_ms < deadline)
    }

    /// A lost character could turn a malformed SET into a different valid
    /// command. Discard its entire line, including any prefix already received.
    pub fn receive_error(&mut self) {
        self.len = 0;
        self.discard_line = true;
    }

    /// Feed one radio UART byte. Only complete CR-terminated lines are interpreted.
    /// A handler for a different model cannot service this session.
    /// A returned response belongs to the current exchange and should be sent before polling.
    pub fn receive<A>(&mut self, byte: u8, now_ms: u64, properties: &mut A) -> Option<Frame>
    where
        P: Endpoint<A>,
    {
        self.receive_with(byte, now_ms, properties, P::respond)
    }

    #[inline(always)]
    fn receive_with<A>(
        &mut self,
        byte: u8,
        now_ms: u64,
        properties: &mut A,
        respond: impl FnOnce(P, &mut A, &str, &str) -> Option<Frame>,
    ) -> Option<Frame>
    where
        P: Endpoint<A>,
    {
        let before = self.phase;
        let reply = self.receive_byte(byte, now_ms, properties, respond);
        if reply.is_none()
            && matches!(before, Phase::AwaitDown { .. })
            && matches!(self.phase, Phase::AwaitResult { .. })
        {
            self.phase = before;
        }
        reply
    }

    // Keep the frame returned by the endpoint in the caller's buffer.
    // The caller rolls back AwaitResult if formatting failed.
    #[inline(never)]
    fn receive_byte<A>(
        &mut self,
        byte: u8,
        now_ms: u64,
        properties: &mut A,
        respond: impl FnOnce(P, &mut A, &str, &str) -> Option<Frame>,
    ) -> Option<Frame>
    where
        P: Endpoint<A>,
    {
        if byte != b'\r' {
            if self.discard_line || (self.len == 0 && byte == b'\n') {
                return None;
            }
            if let Some(slot) = self.line[..miio_device::LINE_MAX]
                .get_mut(self.len)
                .filter(|_| matches!(byte, b' '..=b'~'))
            {
                *slot = byte;
                self.len += 1;
            } else {
                self.discard_line = true;
            }
            return None;
        }
        let len = core::mem::take(&mut self.len);
        if core::mem::take(&mut self.discard_line) {
            return None;
        }
        let line = core::str::from_utf8(&self.line[..len]).ok()?;
        match self.phase {
            Phase::AwaitIdentity { sent, deadline } if now_ms < deadline && line == "ok" => {
                if sent + 1 < self.profile.announcements().len() {
                    return self.announce(sent + 1, now_ms);
                }
                if !P::NETWORK && self.queries.schedule.startup.is_empty() {
                    self.schedule_poll(now_ms);
                    return None;
                }
                self.next_query(now_ms)
            }
            Phase::AwaitQuery {
                query,
                deadline,
                poll_at,
            } if now_ms < deadline && self.profile.owns(properties) => {
                self.queries
                    .accept(now_ms, query, line, self.profile, properties)?;
                let schedule = self.queries.schedule;
                if matches!(query, Query::Mac | Query::Country)
                    && (schedule.metadata.is_none() || !schedule.startup.is_empty())
                {
                    return self.next_query(now_ms);
                }
                if let Some(metadata) = schedule.metadata {
                    self.phase = Phase::Poll {
                        at: poll_at
                            .unwrap_or_else(|| now_ms.saturating_add(metadata.poll_delay_ms)),
                    };
                } else {
                    self.schedule_poll(now_ms);
                }
                None
            }
            Phase::AwaitReport { deadline } | Phase::AwaitEvent { deadline }
                if now_ms < deadline && line == "ok" =>
            {
                if let Some(delay_ms) = self.queries.schedule.report_poll_ms {
                    self.phase = Phase::Poll {
                        at: now_ms.saturating_add(delay_ms),
                    };
                } else {
                    self.schedule_poll(now_ms);
                }
                None
            }
            #[cfg(feature = "delegated")]
            Phase::AwaitDelegated { deadline }
                if now_ms < deadline && (line == "ok" || line.starts_with("error")) =>
            {
                self.schedule_poll(now_ms);
                None
            }
            Phase::AwaitResult { deadline } if now_ms < deadline && line == "ok" => {
                self.schedule_poll(now_ms);
                None
            }
            Phase::AwaitDown { deadline } if now_ms < deadline && self.profile.owns(properties) => {
                let command = line.strip_prefix("down ")?;
                self.profile.downlink(properties, now_ms);
                if P::NETWORK
                    && let Some(token) = command.strip_prefix("MIIO_net_change ")
                    && let Some(net) = miio_device::parse_network_reply(token.as_bytes())
                {
                    let online = net == miio_device::NetState::Cloud;
                    self.queries.network(now_ms, online);
                    self.profile.set_cloud(properties, online);
                    self.schedule_poll(now_ms);
                    return None;
                }
                match command {
                    "none" => {
                        self.schedule_poll(now_ms);
                        None
                    }
                    _ => {
                        self.phase = Phase::AwaitResult {
                            deadline: reply_deadline(now_ms),
                        };
                        respond(self.profile, properties, line, command)
                    }
                }
            }
            _ => None,
        }
    }

    fn announce(&mut self, sent: usize, now_ms: u64) -> Option<Frame> {
        self.discard_partial_line();
        let field = *self.profile.announcements().get(sent)?;
        let frame = self.profile.announce(field)?;
        self.phase = Phase::AwaitIdentity {
            sent,
            deadline: reply_deadline(now_ms),
        };
        Some(frame)
    }

    fn discard_partial_line(&mut self) {
        // A partial frame from the previous exchange cannot become a new frame.
        self.discard_line |= self.len != 0;
        self.len = 0;
    }

    fn next_query(&mut self, now_ms: u64) -> Option<Frame> {
        if !self.identity_started {
            let schedule = self.queries.schedule;
            if now_ms >= schedule.announce_ms {
                self.identity_started = true;
                return self.announce(0, now_ms);
            }
            if now_ms >= self.startup_poll_at_ms {
                let poll = schedule.startup_poll?;
                self.startup_poll_at_ms = now_ms.saturating_add(poll.interval_ms);
                return self.query(Query::Poll, now_ms);
            }
            return None;
        }
        let query = self.queries.next(now_ms, P::NETWORK);
        self.query(query, now_ms)
    }

    fn query(&mut self, query: Query, now_ms: u64) -> Option<Frame> {
        self.discard_partial_line();
        let metadata = self.queries.schedule.metadata;
        let deadline = match (metadata, query) {
            (Some(metadata), Query::Time) => now_ms.saturating_add(metadata.clock_reply_ms),
            _ => reply_deadline(now_ms),
        };
        self.phase = match query {
            Query::Poll => {
                self.last_poll_at_ms = Some(now_ms);
                Phase::AwaitDown { deadline }
            }
            _ => Phase::AwaitQuery {
                query,
                deadline,
                poll_at: match self.phase {
                    Phase::Poll { at }
                        if metadata.is_some_and(|cadence| cadence.keep_scheduled_poll) =>
                    {
                        Some(at)
                    }
                    _ => None,
                },
            },
        };
        Line::from_line(query.command())
    }

    fn ready_for_report(&self) -> bool {
        self.identity_started
            && matches!(self.phase, Phase::Poll { .. })
            && self.len == 0
            && !self.discard_line
    }

    fn schedule_poll(&mut self, now_ms: u64) {
        let schedule = self.queries.schedule;
        let at = if !self.identity_started {
            schedule.announce_ms.min(self.startup_poll_at_ms)
        } else if schedule.startup.is_empty() {
            now_ms.saturating_add(schedule.poll_ms)
        } else {
            now_ms
        };
        self.phase = Phase::Poll { at };
    }
}

fn reply_deadline(now_ms: u64) -> u64 {
    now_ms.saturating_add(miio_device::REPLY_MS)
}
