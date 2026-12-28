//! Optional requests to the radio. A missing metadata reply must never
//! prevent the next command poll or make a command valid outside a poll.
use super::Endpoint;

/// Radio metadata requested after the identity exchange.
#[derive(Clone, Copy)]
pub enum Query {
    /// Let the radio deliver a command before requesting metadata.
    Poll,
    /// Read and discard the hardware address.
    Mac,
    /// Read the two-letter region.
    Country,
    /// Refresh the connection state.
    Network,
    /// Read the radio's clock.
    Time,
}

impl Query {
    pub(super) fn command(self) -> &'static str {
        match self {
            Self::Poll => "get_down",
            Self::Mac => "mac",
            Self::Country => "country_code",
            Self::Network => "net",
            Self::Time => "time",
        }
    }
}

/// Downlink polls while the controller prepares to announce its identity.
#[derive(Clone, Copy)]
pub struct StartupPoll {
    /// Earliest poll, in monotonic milliseconds from startup.
    pub first_ms: u64,
    /// Minimum interval between startup polls.
    pub interval_ms: u64,
}

/// Timing for metadata exchanges that can run between command polls.
#[derive(Clone, Copy)]
pub struct MetadataCadence {
    /// Delay after a metadata reply before resuming command polls.
    pub poll_delay_ms: u64,
    /// How long a missing clock reply can occupy the link.
    pub clock_reply_ms: u64,
    /// Keep a poll already scheduled before the metadata exchange.
    pub keep_scheduled_poll: bool,
}

/// All times are monotonic milliseconds from controller startup.
#[derive(Clone, Copy)]
pub struct Schedule {
    /// Earliest identity announcement.
    pub announce_ms: u64,
    /// An optional downlink cadence before the announcement.
    pub startup_poll: Option<StartupPoll>,
    /// One-time requests in wire order, before the first network check.
    pub startup: &'static [Query],
    /// Idle interval after a completed exchange.
    pub poll_ms: u64,
    /// Earliest network query.
    pub first_network_ms: u64,
    /// Zero disables periodic network checks.
    pub network_interval_ms: u64,
    /// Continue periodic network checks while connected.
    pub check_online: bool,
    /// Zero disables periodic clock queries.
    pub clock_interval_ms: u64,
    /// A separate cadence for metadata requests and their replies.
    pub metadata: Option<MetadataCadence>,
    /// Delay after an unsolicited frame's acknowledgement, or the normal poll delay.
    pub report_poll_ms: Option<u64>,
}

impl Schedule {
    /// Announce, read the network state once and poll for commands.
    pub const BASIC: Self = Self {
        announce_ms: 0,
        startup_poll: None,
        startup: &[],
        poll_ms: miio_device::POLL_MS,
        first_network_ms: 0,
        network_interval_ms: 0,
        check_online: false,
        clock_interval_ms: 0,
        metadata: None,
        report_poll_ms: None,
    };
}

pub(super) struct Queries {
    pub schedule: Schedule,
    network_at: u64,
    clock_at: u64,
}

impl Queries {
    pub const fn new(schedule: Schedule) -> Self {
        Self {
            network_at: schedule.first_network_ms,
            clock_at: if schedule.clock_interval_ms == 0 {
                u64::MAX
            } else {
                schedule.clock_interval_ms
            },
            schedule,
        }
    }

    pub fn next(&mut self, now: u64, network: bool) -> Query {
        while let Some((&query, rest)) = self.schedule.startup.split_first() {
            self.schedule.startup = rest;
            if network || !matches!(query, Query::Network) {
                return query;
            }
        }
        self.periodic(now, network).unwrap_or(Query::Poll)
    }

    pub fn periodic(&mut self, now: u64, network: bool) -> Option<Query> {
        if network && now >= self.network_at {
            self.network(now, false);
            return Some(Query::Network);
        }
        if now >= self.clock_at {
            self.clock_at = now.saturating_add(self.schedule.clock_interval_ms);
            return Some(Query::Time);
        }
        None
    }

    pub fn network(&mut self, now: u64, online: bool) {
        self.network_at =
            if self.schedule.network_interval_ms == 0 || online && !self.schedule.check_online {
                u64::MAX
            } else {
                now.saturating_add(self.schedule.network_interval_ms)
            };
    }

    pub fn accept<A>(
        &mut self,
        now: u64,
        query: Query,
        line: &str,
        profile: impl Endpoint<A>,
        state: &mut A,
    ) -> Option<()> {
        match query {
            Query::Poll => return None,
            Query::Mac => {
                (line.len() == 12 && line.bytes().all(|c| c.is_ascii_hexdigit())).then_some(())?
            }
            Query::Country => {
                let code = line.strip_prefix("country_code ").unwrap_or(line);
                if code.len() != 2 || !code.bytes().all(|b| b.is_ascii_uppercase()) {
                    return None;
                }
                profile.set_country(state, code);
            }
            Query::Network => {
                let net = miio_device::parse_network_reply(line.as_bytes())?;
                let online = net == miio_device::NetState::Cloud;
                self.network(now, online);
                profile.set_cloud(state, online);
            }
            Query::Time => {
                line.parse::<u32>().ok()?;
            }
        }
        Some(())
    }
}
