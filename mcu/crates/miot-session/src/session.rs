mod reports;

use crate::wire::Line;
use crate::{Frame, Identity, Properties, identity::Announcement, numeric};
pub use reports::{Fields, Reports};

#[derive(Clone, Copy)]
enum Phase {
    Announce,
    AwaitIdentity { sent: Announcement, deadline: u64 },
    Poll { at: u64 },
    AwaitDown { deadline: u64 },
    AwaitResult { deadline: u64 },
    AwaitNetwork { deadline: u64 },
    AwaitEvent { deadline: u64 },
    AwaitReport { deadline: u64 },
}

/// MCU side of a UART session. A bare command cannot change state before a `get_down` poll.
/// The caller supplies monotonic milliseconds and handles transmission of returned frames.
pub struct Link {
    identity: Identity,
    phase: Phase,
    rx: [u8; miio_device::LINE_MAX],
    len: usize,
    discard_line: bool,
}

impl Link {
    /// One identity for the life of the connection.
    pub const fn new(identity: Identity) -> Self {
        Self {
            identity,
            phase: Phase::Announce,
            rx: [0; miio_device::LINE_MAX],
            len: 0,
            discard_line: false,
        }
    }

    /// Advance the transmit side, including timeouts for an unanswered exchange.
    pub fn poll(&mut self, now_ms: u64) -> Option<Frame> {
        match self.phase {
            Phase::Announce => self.announce(Announcement::Model, now_ms),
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
                {
                    self.phase = Phase::AwaitNetwork {
                        deadline: reply_deadline(now_ms),
                    };
                    Line::from_line("net")
                }
            }
            Phase::AwaitNetwork { deadline }
                if now_ms < deadline && properties.model() == self.identity.model =>
            {
                let net = miio_device::parse_network_reply(line.as_bytes())?;
                properties.set_cloud(net == miio_device::NetState::Cloud);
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
            Phase::AwaitDown { deadline }
                if now_ms < deadline && properties.model() == self.identity.model =>
            {
                let command = line.strip_prefix("down ")?;
                if let Some(token) = command.strip_prefix("MIIO_net_change ")
                    && let Some(net) = miio_device::parse_network_reply(token.as_bytes())
                {
                    properties.set_cloud(net == miio_device::NetState::Cloud);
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
