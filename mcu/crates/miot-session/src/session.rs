mod queries;
mod reports;
use queries::Queries;
pub use queries::{MetadataCadence, Query, Schedule, StartupPoll};

use crate::wire::Line;
use crate::{Frame, Identity, Properties, identity::Announcement, numeric};
pub use reports::{Fields, FollowUpPlan, FollowUpTiming, PollConfirmation, ReportPlan, Reports};

#[derive(Clone, Copy)]
enum Phase {
    AwaitIdentity {
        sent: Announcement,
        deadline: u64,
    },
    Poll {
        at: u64,
    },
    AwaitDown {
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

/// MCU side of a UART session. A bare command cannot change state before a `get_down` poll.
/// The caller supplies monotonic milliseconds and handles transmission of returned frames.
pub struct Link {
    identity: Identity,
    phase: Phase,
    identity_started: bool,
    startup_poll_at_ms: u64,
    last_poll_at_ms: Option<u64>,
    queries: Queries,
    rx: [u8; miio_device::LINE_MAX],
    len: usize,
    discard_line: bool,
}

impl Link {
    /// One identity for the life of the connection.
    pub const fn new(identity: Identity) -> Self {
        Self::with_schedule(identity, Schedule::BASIC)
    }

    /// Use the selected radio's metadata requests and poll intervals.
    pub const fn with_schedule(identity: Identity, schedule: Schedule) -> Self {
        Self {
            queries: Queries::new(schedule),
            identity,
            phase: Phase::Poll { at: 0 },
            identity_started: false,
            startup_poll_at_ms: match schedule.startup_poll {
                Some(poll) => poll.first_ms,
                None => u64::MAX,
            },
            last_poll_at_ms: None,
            rx: [0; miio_device::LINE_MAX],
            len: 0,
            discard_line: false,
        }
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
                let query = self.queries.periodic(now_ms)?;
                self.query(query, now_ms)
            }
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

    /// Feed one radio UART byte. Only complete CR-terminated lines are interpreted.
    /// A handler for a different model cannot service this session.
    /// A returned response belongs to the current exchange and should be sent before polling.
    pub fn receive(
        &mut self,
        byte: u8,
        now_ms: u64,
        properties: &mut impl Properties,
    ) -> Option<Frame> {
        if byte != b'\r' {
            if self.discard_line || (self.len == 0 && byte == b'\n') {
                return None;
            }
            if let Some(slot) = self
                .rx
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
        let line = core::str::from_utf8(&self.rx[..len]).ok()?;
        match self.phase {
            Phase::AwaitIdentity { sent, deadline } if now_ms < deadline && line == "ok" => {
                if let Some(next) = sent.next() {
                    return self.announce(next, now_ms);
                }
                self.next_query(now_ms)
            }
            Phase::AwaitQuery {
                query,
                deadline,
                poll_at,
            } if now_ms < deadline && properties.model() == self.identity.model => {
                self.queries.accept(now_ms, query, line, properties)?;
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
            Phase::AwaitResult { deadline } if now_ms < deadline && line == "ok" => {
                self.schedule_poll(now_ms);
                None
            }
            Phase::AwaitDown { deadline }
                if now_ms < deadline && properties.model() == self.identity.model =>
            {
                let command = line.strip_prefix("down ")?;
                if let Some(token) = command.strip_prefix("MIIO_net_change ")
                    && let Some(net) = miio_device::parse_network_reply(token.as_bytes())
                {
                    let online = net == miio_device::NetState::Cloud;
                    self.queries.network(now_ms, online);
                    properties.set_cloud(online);
                    self.schedule_poll(now_ms);
                    return None;
                }
                match command {
                    "none" => {
                        self.schedule_poll(now_ms);
                        None
                    }
                    _ => {
                        let frame = self.respond(line, command, properties)?;
                        self.phase = Phase::AwaitResult {
                            deadline: reply_deadline(now_ms),
                        };
                        Some(frame)
                    }
                }
            }
            _ => None,
        }
    }

    fn respond(
        &self,
        line: &str,
        command: &str,
        properties: &mut impl Properties,
    ) -> Option<Frame> {
        match command {
            "MIIO_model_req" => Announcement::Model.frame(self.identity),
            "MIIO_mcu_version_req" => Announcement::Version.frame(self.identity),
            _ => numeric::reply(line, properties),
        }
    }

    fn announce(&mut self, sent: Announcement, now_ms: u64) -> Option<Frame> {
        self.discard_partial_line();
        let frame = sent.frame(self.identity)?;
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
                return self.announce(Announcement::Model, now_ms);
            }
            if now_ms >= self.startup_poll_at_ms {
                let poll = schedule.startup_poll?;
                self.startup_poll_at_ms = now_ms.saturating_add(poll.interval_ms);
                return self.query(Query::Poll, now_ms);
            }
            return None;
        }
        let query = self.queries.next(now_ms);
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
