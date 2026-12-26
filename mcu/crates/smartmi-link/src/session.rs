use core::fmt::Write;

use crate::wire::Line;
use crate::{Dialect, Frame, Model, Properties, legacy, numeric};

#[derive(Clone, Copy)]
enum Phase {
    Announce,
    AwaitModel { deadline: u64 },
    Poll { at: u64 },
    AwaitDown { deadline: u64 },
    AwaitResult { deadline: u64 },
}

/// MCU side of a UART session. A bare command cannot change state before a `get_down` poll.
/// The caller supplies monotonic milliseconds and handles transmission of returned frames.
pub struct Link {
    model: Model,
    phase: Phase,
    rx: [u8; miio_device::LINE_MAX],
    len: usize,
    discard_line: bool,
}

impl Link {
    /// Start a session for an exact product ID.
    pub const fn new(model: Model) -> Self {
        Self {
            model,
            phase: Phase::Announce,
            rx: [0; miio_device::LINE_MAX],
            len: 0,
            discard_line: false,
        }
    }

    /// Advance the transmit side, including timeouts for an unanswered exchange.
    pub fn poll(&mut self, now_ms: u64) -> Option<Frame> {
        match self.phase {
            Phase::Announce => self.announce(now_ms),
            Phase::AwaitModel { deadline } if now_ms >= deadline => self.announce(now_ms),
            Phase::Poll { at } if now_ms >= at => self.get_down(now_ms),
            Phase::AwaitDown { deadline } | Phase::AwaitResult { deadline }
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
            Phase::AwaitModel { deadline } | Phase::AwaitResult { deadline }
                if now_ms < deadline && line == "ok" =>
            {
                self.schedule_poll(now_ms);
                None
            }
            Phase::AwaitDown { deadline }
                if now_ms < deadline && properties.model() == self.model =>
            {
                let command = line.strip_prefix("down ")?;
                match command {
                    "none" => {
                        self.schedule_poll(now_ms);
                        None
                    }
                    "MIIO_model_req" => self.announce(now_ms),
                    _ => {
                        let frame = match self.model.dialect() {
                            Dialect::Numeric => numeric::reply(line, properties),
                            Dialect::Legacy => legacy::reply(command, properties),
                        }?;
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

    fn announce(&mut self, now_ms: u64) -> Option<Frame> {
        self.discard_partial_line();
        let mut frame = Line::new();
        write!(frame, "model {}", self.model.id()).ok()?;
        self.phase = Phase::AwaitModel {
            deadline: reply_deadline(now_ms),
        };
        Some(frame.finish())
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
