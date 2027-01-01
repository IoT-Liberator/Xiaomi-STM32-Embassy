//! The request of the panel that the host opens a Matter commissioning window, and the answer to
//! it. The caller asks for it, [`Device`] sends it between the other lines.

use super::{Device, IdentityLine, SentLine};
use crate::text::write_line;
use crate::{COMMISSION_TRIES, EXTENSION_SERVICE, REPLY_MS};

/// How the ESP32 answered the commissioning request ([`Device::request_commissioning`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommissioningAnswer {
    /// `ok`: a commissioning window is opening.
    Accepted,
    /// `error`: refused (no controller slot, another window or a reset pending, no Matter).
    Refused,
    /// No answer after [`COMMISSION_TRIES`] sends.
    Unanswered,
}

impl Device {
    /// Ask the ESP32 to open a commissioning window (`event_occured 91 1`). `false` when the
    /// host is not extended or a request is already pending.
    pub fn request_commissioning(&mut self) -> bool {
        if !self.extended || !self.profile().display || self.commission.is_some() {
            return false;
        }
        self.commission = Some(0);
        self.commission_at = 0;
        true
    }

    /// How the ESP32 answered the last commissioning request, once.
    pub fn take_commissioning(&mut self) -> Option<CommissioningAnswer> {
        self.commission_outcome.take()
    }

    /// After a send of the commissioning request went unanswered: give up after the last one.
    pub(super) fn commission_unanswered(&mut self) {
        if self
            .commission
            .is_some_and(|sends| sends >= COMMISSION_TRIES)
        {
            self.commission = None;
            self.commission_outcome = Some(CommissioningAnswer::Unanswered);
        }
    }

    /// `event_occured 91 1`, the panel's commissioning request, while extended: one send per
    /// second, [`COMMISSION_TRIES`] at most.
    pub(super) fn send_commission(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        let sends = self.commission?;
        if !self.extended
            || !matches!(self.step, IdentityLine::Ready)
            || now_ms < self.commission_at
        {
            return None;
        }
        let n = write_line(out, |w| {
            w.str("event_occured ")?;
            w.u16(EXTENSION_SERVICE)?;
            w.str(" 1")
        })?;
        self.commission = Some(sends.saturating_add(1));
        self.commission_at = now_ms.saturating_add(REPLY_MS);
        self.arm_ack(now_ms, SentLine::CommissioningAnswer);
        Some(n)
    }
}
