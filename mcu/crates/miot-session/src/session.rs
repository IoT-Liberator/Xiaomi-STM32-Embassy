mod reports;

use crate::wire::Line;
use crate::{Announcement, Frame, Identity};
pub use reports::{Delivery, Fields, Reports};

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

    /// Update the host network state for protocols that request it.
    fn set_cloud(self, _unit: &mut A, _connected: bool) {}

    /// Respond to a solicited command. The full line is available for numeric parsing.
    fn respond(self, unit: &mut A, line: &str, command: &str) -> Option<Frame>;

    /// Consume the next event when there is space to retain it.
    fn take_event(unit: &mut A) -> Option<Self::Event>;

    /// Encode the pending event for this protocol.
    fn event(self, event: Self::Event) -> Option<Frame>;

    /// Format a coherent report relative to the acknowledged baseline.
    fn changes(unit: &A, history: &mut Delivery<A, Self::Event>) -> Option<Frame>;
}

#[derive(Clone, Copy)]
enum Phase {
    Announce,
    AwaitIdentity { sent: usize, deadline: u64 },
    Poll { at: u64 },
    AwaitDown { deadline: u64 },
    AwaitResult { deadline: u64 },
    AwaitNetwork { deadline: u64 },
    AwaitEvent { deadline: u64 },
    AwaitReport { deadline: u64 },
}

/// Standard numeric session with a network query after identity.
pub type Link = Session<Identity>;

/// MCU side of a UART session. A bare command cannot change state before a `get_down` poll.
/// The caller supplies monotonic milliseconds and handles transmission of returned frames.
pub struct Session<P> {
    profile: P,
    phase: Phase,
    rx: [u8; miio_device::LINE_MAX],
    len: usize,
    discard_line: bool,
}

impl<P: Handshake> Session<P> {
    /// One identity for the life of the connection.
    pub const fn new(profile: P) -> Self {
        Self {
            profile,
            phase: Phase::Announce,
            rx: [0; miio_device::LINE_MAX],
            len: 0,
            discard_line: false,
        }
    }

    /// Advance the transmit side, including timeouts for an unanswered exchange.
    pub fn poll(&mut self, now_ms: u64) -> Option<Frame> {
        match self.phase {
            Phase::Announce => self.announce(0, now_ms),
            Phase::AwaitIdentity { sent, deadline } if now_ms >= deadline => {
                self.announce(sent, now_ms)
            }
            Phase::Poll { at } if now_ms >= at => self.get_down(now_ms),
            Phase::AwaitDown { deadline }
            | Phase::AwaitNetwork { deadline }
            | Phase::AwaitEvent { deadline }
            | Phase::AwaitResult { deadline }
            | Phase::AwaitReport { deadline }
                if now_ms >= deadline =>
            {
                self.get_down(now_ms)
            }
            _ => None,
        }
    }

    /// Feed one radio UART byte. Only complete CR-terminated lines are interpreted.
    /// A handler for a different model cannot service this session.
    /// A returned response belongs to the current exchange and should be sent before polling.
    pub fn receive<A>(&mut self, byte: u8, now_ms: u64, properties: &mut A) -> Option<Frame>
    where
        P: Endpoint<A>,
    {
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
                if sent + 1 < self.profile.announcements().len() {
                    return self.announce(sent + 1, now_ms);
                }
                if !P::NETWORK {
                    self.schedule_poll(now_ms);
                    return None;
                }
                self.phase = Phase::AwaitNetwork {
                    deadline: reply_deadline(now_ms),
                };
                Line::from_line("net")
            }
            Phase::AwaitNetwork { deadline }
                if now_ms < deadline && self.profile.owns(properties) =>
            {
                let net = miio_device::parse_network_reply(line.as_bytes())?;
                self.profile
                    .set_cloud(properties, net == miio_device::NetState::Cloud);
                self.schedule_poll(now_ms);
                None
            }
            Phase::AwaitResult { deadline }
            | Phase::AwaitReport { deadline }
            | Phase::AwaitEvent { deadline }
                if now_ms < deadline && line == "ok" =>
            {
                self.schedule_poll(now_ms);
                None
            }
            Phase::AwaitDown { deadline } if now_ms < deadline && self.profile.owns(properties) => {
                let command = line.strip_prefix("down ")?;
                if P::NETWORK
                    && let Some(token) = command.strip_prefix("MIIO_net_change ")
                    && let Some(net) = miio_device::parse_network_reply(token.as_bytes())
                {
                    self.profile
                        .set_cloud(properties, net == miio_device::NetState::Cloud);
                    self.schedule_poll(now_ms);
                    return None;
                }
                match command {
                    "none" => {
                        self.schedule_poll(now_ms);
                        None
                    }
                    _ => {
                        let frame = self.profile.respond(properties, line, command)?;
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

    fn get_down(&mut self, now_ms: u64) -> Option<Frame> {
        self.discard_partial_line();
        self.phase = Phase::AwaitDown {
            deadline: reply_deadline(now_ms),
        };
        Line::from_line("get_down")
    }

    fn schedule_poll(&mut self, now_ms: u64) {
        self.phase = Phase::Poll {
            at: now_ms.saturating_add(miio_device::POLL_MS),
        };
    }
}

fn reply_deadline(now_ms: u64) -> u64 {
    now_ms.saturating_add(miio_device::REPLY_MS)
}
