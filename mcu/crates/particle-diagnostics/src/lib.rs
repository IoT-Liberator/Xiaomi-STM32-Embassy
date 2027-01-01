//! Service 91 capture and arbitration between diagnostics and normal sampling.
//! The sensor task retains both halves of the physical UART throughout.
//! The sole decoder is drv_pms::Driver. See wire.rs for authorization
//! and capture.rs for absolute byte cursors and loss accounting.
#![no_std]
#![forbid(unsafe_code)]
mod capture;
mod wire;
use capture::Capture;
use drv_pms::{Driver, Sample, State};
pub use wire::Origin;

/// Maximum decoded 91:43 request. Encoding as hex takes two characters per byte.
pub const REQUEST_BYTES: usize = 48;
/// Largest UART command after the ID, operation and window.
pub const MAX_TX: usize = REQUEST_BYTES - (4 + 1 + 2);

/// One write on the particle port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    data: [u8; MAX_TX],
    len: u8,
}
impl Packet {
    fn new(data: &[u8]) -> Self {
        let mut packet = Self {
            data: [0; MAX_TX],
            len: data.len() as u8,
        };
        packet.data[..data.len()].copy_from_slice(data);
        packet
    }
    /// Exact bytes with no additions.
    pub fn bytes(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}

/// Sensor line level and at most one UART write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    /// Includes a qualified recovery pulse.
    pub enabled: bool,
    /// Queue once and call [Monitor::transmitted] on completion.
    pub write: Option<Packet>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Phase {
    Idle,
    Pending,
    Receiving,
    Complete,
    Timeout,
    Overflow,
    Failed,
    Recovering,
}
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Operation {
    Capture,
    Query,
    Wake,
    Identify,
    Resync,
    Pulse,
    Resume,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    id: u32,
    op: Operation,
    duration: u16,
    payload: Packet,
}

/// The OLED session. No capture buffer is linked into the polled application.
pub struct Monitor {
    driver: Driver,
    pulse: bool,
    capture: Capture,
    burst: capture::Burst,
    request: Request,
    phase: Phase,
    terminal: Phase,
    started: u64,
    deadline: u64,
    grant_until: u64,
    flags: u8,
    pending_tx: Option<Packet>,
    raw_tx: bool,
    enabled: bool,
    abort: bool,
    lost: u32,
    overflows: u32,
    tx_failures: u32,
    rx_gaps: u32,
}
impl Monitor {
    /// Only board wiring selects whether a low pulse is permitted.
    pub const fn new(pulse_ms: Option<u16>) -> Self {
        Self {
            driver: Driver::new(pulse_ms),
            pulse: pulse_ms.is_some(),
            capture: Capture::new(),
            burst: capture::Burst::new(),
            request: Request {
                id: 0,
                op: Operation::Capture,
                duration: 0,
                payload: Packet {
                    data: [0; MAX_TX],
                    len: 0,
                },
            },
            phase: Phase::Idle,
            terminal: Phase::Complete,
            started: 0,
            deadline: 0,
            grant_until: 0,
            flags: 0,
            pending_tx: None,
            raw_tx: false,
            enabled: true,
            abort: false,
            lost: 0,
            overflows: 0,
            tx_failures: 0,
            rx_gaps: 0,
        }
    }

    /// The current identity, measurements and recovery state.
    pub fn driver(&self) -> &Driver {
        &self.driver
    }

    /// Timestamp the falling edge after the board applies the requested level.
    pub fn control_fell(&mut self, at_ms: u64) {
        self.driver.control_fell(at_ms);
    }

    /// Drive deadlines even if neither UART produces data.
    pub fn busy(&self) -> bool {
        self.running() || self.driver.busy() || self.pending_tx.is_some()
    }

    fn running(&self) -> bool {
        matches!(
            self.phase,
            Phase::Pending | Phase::Receiving | Phase::Recovering
        )
    }

    fn record(&mut self, dir: u8, at: u64, data: &[u8]) {
        if !self.running() || at < self.started || at >= self.deadline {
            return;
        }
        let lost = if dir == 0 && self.request.op == Operation::Capture {
            self.burst.receive(&mut self.capture, at, data)
        } else {
            self.burst.flush(&mut self.capture) + self.capture.record(dir, at, data)
        };
        self.note_loss(lost);
    }

    fn note_loss(&mut self, lost: u32) {
        if lost > 0 {
            self.overflows = self.overflows.saturating_add(1);
            self.lost = self.lost.saturating_add(lost);
        }
    }

    /// Stamp each hardware batch before decoding it, even invalid bytes.
    pub fn receive(&mut self, at: u64, data: &[u8]) -> Option<Sample> {
        self.record(0, at, data);
        if self.phase == Phase::Receiving
            && at >= self.started
            && at < self.deadline
            && !data.is_empty()
        {
            self.flags |= 2;
        }
        if self.raw_tx || self.driver.state() == State::Suspended {
            return None;
        }
        let mut sample = None;
        for &byte in data {
            if let Some(frame) = self.driver.push(at, byte) {
                if self.running()
                    && at >= self.started
                    && at < self.deadline
                    && (self.request.op == Operation::Capture
                        || self.phase == Phase::Recovering
                            && (self.driver.state() == State::Streaming || frame.identify))
                {
                    self.flags |= 4;
                }
                sample = Some(frame);
            }
        }
        sample
    }

    /// UART errors and lost input batches both break framing.
    pub fn error(&mut self, at: u64, dropped: u32) {
        self.rx_gaps = self.rx_gaps.saturating_add(dropped);
        self.record(2, at, &[if dropped == 0 { 2 } else { 4 }]);
        self.driver.uart_error();
    }

    /// A completed write is distinct from any later receive event.
    pub fn transmitted(&mut self, at: u64, ok: bool) {
        let Some(packet) = self.pending_tx.take() else {
            return;
        };
        if ok {
            self.record(1, at, packet.bytes());
            if self.running()
                && at >= self.started
                && at < self.deadline
                && (self.request.op != Operation::Query || self.raw_tx)
            {
                self.flags |= 1;
            }
        } else {
            self.record(2, at, &[3]);
            self.tx_failures = self.tx_failures.saturating_add(1);
        }
        if core::mem::take(&mut self.raw_tx) {
            if self.phase != Phase::Pending {
                return;
            }
            if !ok {
                self.finish_query(at, Phase::Failed)
            } else {
                self.phase = Phase::Receiving;
                self.deadline = at.saturating_add(self.request.duration.into());
            }
        } else {
            self.driver.transmitted(at, ok)
        }
    }

    fn finish_query(&mut self, now: u64, result: Phase) {
        self.driver.resume();
        self.terminal = result;
        self.phase = Phase::Recovering;
        self.deadline = now.saturating_add(5000);
    }

    fn begin(&mut self, now: u64) -> Option<Packet> {
        use Operation::*;
        if self.driver.busy() || self.pending_tx.is_some() {
            return None;
        }
        let accepted = match self.request.op {
            Query if self.driver.suspend() => {
                self.raw_tx = true;
                return Some(self.request.payload);
            }
            Wake => self.driver.wake(),
            Identify => self.driver.identify(),
            Pulse => self.driver.recover(),
            Resync => {
                self.driver.reset();
                true
            }
            Resume if self.driver.suspend() => {
                self.driver.resume();
                true
            }
            _ => false,
        };
        self.phase = if accepted {
            Phase::Recovering
        } else {
            Phase::Failed
        };
        self.deadline = now.saturating_add(5000);
        None
    }

    fn release(&mut self) {
        // A queued request must never cancel an unrelated automatic
        // identification that already owned the port.
        if self.request.op == Operation::Identify && self.phase == Phase::Recovering {
            self.driver.cancel_identification();
        }
        self.driver.resume();
    }

    fn progress(&mut self, now: u64, active: bool, update: bool) -> Option<Packet> {
        if !self.running() {
            return None;
        }
        if self.burst.due(now) || now >= self.deadline || self.abort || update {
            let lost = self.burst.flush(&mut self.capture);
            self.note_loss(lost);
        }
        let privileged = self.request.op != Operation::Capture;
        if self.abort || update || (privileged && (!active || now >= self.grant_until)) {
            self.release();
            self.phase = Phase::Failed;
            return None;
        }
        // The confirmation belongs to the acquisition window even if the
        // next poll runs late or the new frame starts a fresh identity query.
        if self.phase == Phase::Recovering && self.flags & 4 != 0 {
            self.phase = self.terminal;
            return None;
        }
        if now >= self.deadline {
            if self.phase == Phase::Receiving && self.request.op == Operation::Query {
                self.finish_query(
                    now,
                    if self.flags & 2 == 0 {
                        Phase::Timeout
                    } else {
                        Phase::Complete
                    },
                );
            } else if self.phase == Phase::Receiving {
                self.phase = if self.flags & 2 == 0 {
                    Phase::Timeout
                } else {
                    Phase::Complete
                };
            } else {
                self.release();
                self.phase = if self.terminal == Phase::Failed {
                    Phase::Failed
                } else {
                    Phase::Timeout
                };
            }
        } else if self.phase == Phase::Pending && !self.raw_tx {
            return self.begin(now);
        }
        None
    }

    /// Share the same TX slot and power policy with production identification.
    pub fn poll(&mut self, now: u64, scheduled: bool, update: bool) -> Action {
        let raw = self.progress(now, scheduled, update);
        if self.pending_tx.is_none() {
            self.driver.set_active(scheduled);
        }
        let mut on = scheduled;
        let mut write = raw;
        if self.pending_tx.is_none() && raw.is_none() && !update {
            let line = self.driver.poll(now);
            on = line.hold.unwrap_or(scheduled);
            write = line.send.map(Packet::new);
        } else if self.pending_tx.is_some() {
            on = self.enabled;
        }
        if self.enabled != on {
            self.record(2, now, &[u8::from(on)]);
            self.enabled = on;
        }
        if write.is_some() {
            self.pending_tx = write;
        }
        Action { enabled: on, write }
    }
}
