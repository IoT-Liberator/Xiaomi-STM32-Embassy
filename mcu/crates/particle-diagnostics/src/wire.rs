//! Little-endian service 91 v1. The transport encodes a single value as hex.
//! Only the authenticated endpoint could supply a local grant. The existing
//! radio UART cannot distinguish a cloud call from an authenticated LAN call.
use super::{MAX_TX, Monitor, Operation, Packet, Phase, Request, State, capture};

/// Provenance supplied out of band by the receiving transport, never by the request.
#[derive(Clone, Copy)]
pub enum Origin {
    /// Current ESP32 UART. Passive recording only.
    Radio,
    /// Reserved for a future local endpoint that authenticates and authorizes
    /// this exact operation. Deadline is monotonic MCU time in milliseconds.
    AuthorizedLocal {
        /// Expiry of the local grant.
        until_ms: u64,
    },
}

impl Request {
    fn parse(data: &[u8]) -> Option<Self> {
        let [a, b, c, d, op, lo, hi, payload @ ..] = data else {
            return None;
        };
        let id = u32::from_le_bytes([*a, *b, *c, *d]);
        let duration = u16::from_le_bytes([*lo, *hi]);
        if id == 0 || payload.len() > MAX_TX {
            return None;
        }
        let op = match (*op, duration, payload.is_empty()) {
            (0, 1..=60000, true) => Operation::Capture,
            (1, 1..=60000, false) => Operation::Query,
            (2, 0, true) => Operation::Wake,
            (3, 0, true) => Operation::Identify,
            (4, 0, true) => Operation::Resync,
            (5, 0, true) => Operation::Pulse,
            (6, 0, true) => Operation::Resume,
            _ => return None,
        };
        Some(Self {
            id,
            op,
            duration,
            payload: Packet::new(payload),
        })
    }
}
impl Monitor {
    /// SET acknowledges acceptance only. Duplicate requests leave all deadlines
    /// and cursors alone. Older transaction IDs are invalid until reboot.
    pub fn write(&mut self, now: u64, origin: Origin, piid: u16, data: &[u8]) -> bool {
        let grant = match origin {
            Origin::Radio => 0,
            Origin::AuthorizedLocal { until_ms } => until_ms,
        };
        if piid == 45 {
            let [a, b, c, d, action, e, f, g, h] = data else {
                return false;
            };
            let id = u32::from_le_bytes([*a, *b, *c, *d]);
            let offset = u32::from_le_bytes([*e, *f, *g, *h]);
            if id == 0
                || id != self.request.id
                || (self.request.op != Operation::Capture && grant <= now)
            {
                return false;
            }
            return match (*action, offset) {
                (0, _) => self.capture.select(offset),
                (1, 0) => {
                    self.abort = true;
                    true
                }
                _ => false,
            };
        }
        let Some(request) = Request::parse(data) else {
            return false;
        };
        if piid != 43
            || (request.op != Operation::Capture && grant <= now)
            || (request.op == Operation::Pulse && !self.pulse)
        {
            return false;
        }
        if request.id <= self.request.id {
            return request == self.request;
        }
        if self.running() || self.raw_tx {
            return false;
        }
        self.capture.clear();
        // An explicitly authorized measurement command can run before
        // automatic identification even if a frame arrives before poll().
        if request.op == Operation::Query {
            self.driver.set_identification_enabled(false);
        }
        self.request = request;
        self.started = now;
        self.grant_until = grant;
        self.abort = false;
        self.flags = 0;
        self.terminal = Phase::Complete;
        let passive = request.op == Operation::Capture;
        self.phase = if passive {
            Phase::Receiving
        } else {
            Phase::Pending
        };
        self.deadline = now.saturating_add(if passive {
            request.duration.into()
        } else {
            5000
        });
        true
    }

    /// Fill a binary reply, returning the exact number of bytes to hex encode.
    pub fn read(&self, now: u64, piid: u16, out: &mut [u8; 60]) -> usize {
        let stats = self.driver.stats();
        let id = self.request.id.to_le_bytes();
        out.fill(0);
        out[..4].copy_from_slice(&id);
        match piid {
            40 => {
                out[..4].copy_from_slice(&[
                    1,
                    1 | (u8::from(self.pulse) << 2),
                    MAX_TX as u8,
                    capture::PAYLOAD as u8,
                ]);
                out[4..6].copy_from_slice(&(capture::CAPACITY as u16).to_le_bytes());
                out[6..10].copy_from_slice(&id);
                10
            }
            41 => {
                let phase =
                    if self.capture.lost > 0 && !self.running() && self.phase != Phase::Failed {
                        Phase::Overflow
                    } else {
                        self.phase
                    };
                out[4..7].copy_from_slice(&[phase as u8, self.request.op as u8, self.flags]);
                let remaining = if self.running() {
                    self.deadline.saturating_sub(now) as u32
                } else {
                    0
                };
                words(
                    &mut out[7..23],
                    &[
                        self.capture.first,
                        self.capture.end,
                        self.capture.lost,
                        remaining,
                    ],
                );
                23
            }
            42 => {
                out[0..4].fill(0);
                if let (Some(raw), Some(at)) = (self.driver.frame(), self.driver.last_ms()) {
                    out[0] = 1;
                    words(&mut out[1..9], &[stats.valid, at as u32]);
                    out[9..41].copy_from_slice(raw);
                }
                41
            }
            44 => self.capture.fragment(out),
            46 => {
                let age = self.driver.last_ms().map_or(u32::MAX, |at| {
                    now.saturating_sub(at).min(u64::from(u32::MAX - 1)) as u32
                });
                words(
                    &mut out[..40],
                    &[
                        stats.valid,
                        stats.checksum,
                        stats.length,
                        stats.resync,
                        stats.uart_errors,
                        self.lost,
                        self.overflows,
                        age,
                        self.rx_gaps,
                        self.tx_failures,
                    ],
                );
                out[40] = match self.driver.state() {
                    State::Listening => 0,
                    State::Identifying => 1,
                    State::Waking => 2,
                    State::Recovering => 3,
                    State::Streaming => 4,
                    State::Silent => 5,
                    State::Sleeping => 6,
                    State::Suspended => 7,
                };
                41
            }
            _ => 0,
        }
    }
}

fn words(out: &mut [u8], values: &[u32]) {
    for (dest, val) in out.as_chunks_mut::<4>().0.iter_mut().zip(values) {
        dest.copy_from_slice(&val.to_le_bytes());
    }
}
