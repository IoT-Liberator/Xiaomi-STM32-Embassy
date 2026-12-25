//! What goes out next and when: the order of the lines, the next deadline, and what happens when a
//! reply does not come. The caller asks [`Device::poll_tx`] for a line and sleeps until
//! [`Device::next_deadline_ms`].

use super::{Ack, Announce, Device, Owe, Phase, Step, Wait};
use crate::text::write_line;
use crate::{EVENT_TRIES, PEER_LOST_MS, View};

impl Device {
    /// Write the next line, including CR. Zero means nothing is due.
    #[must_use]
    pub fn poll_tx(&mut self, now_ms: u64, view: &View, out: &mut [u8]) -> usize {
        self.tick(now_ms);
        if self.update_quiet() || !matches!(self.phase, Phase::Idle) {
            return 0;
        }
        if let Some(n) = self.send_owed(now_ms, view, out) {
            return n;
        }
        if matches!(self.step, Step::Echo) && now_ms >= self.identity_at {
            let Some(n) = write_line(out, |w| w.str("echo off")) else {
                return 0;
            };
            self.arm_ack(now_ms, Ack::Echo);
            return n;
        }
        if let Some(n) = self.send_model(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_ble_config(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_version(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_restore(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_event(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_commission(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_poll(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_report(now_ms, view, out) {
            return n;
        }
        if let Some(n) = self.send_service91_report(now_ms, view, out) {
            return n;
        }
        self.send_query(now_ms, out).unwrap_or(0)
    }

    /// Absolute time of the next useful [`Self::poll_tx`] or [`Self::push`].
    #[must_use]
    pub fn next_deadline_ms(&self) -> u64 {
        if self.update_quiet() {
            return u64::MAX;
        }
        match self.phase {
            Phase::Await(Wait::Ack { deadline, .. } | Wait::Down { deadline }) => deadline,
            Phase::Idle => {
                let mut when = self.next_poll;
                if !matches!(self.step, Step::Ready) {
                    when = when.min(self.identity_at);
                }
                if !matches!(self.owe, Owe::None) || self.restore_left > 0 || self.event_count > 0 {
                    when = when.min(self.started_ms);
                }
                if matches!(self.step, Step::Ready) {
                    when = when.min(self.time_at);
                }
                if self.report_retry_owed {
                    when = when.min(self.report_retry_at);
                }
                if self.armed {
                    when = when.min(self.down_seen_ms.saturating_add(PEER_LOST_MS));
                    if self.commission.is_some() {
                        when = when.min(self.commission_at);
                    }
                    // A change held back by the rate limit goes out when it ends. Any other change
                    // comes with a wake of its own (a reading, a setting).
                    if self.service91_pending.is_none()
                        && self.service91_report_at > self.service91_report_checked
                    {
                        when = when.min(self.service91_report_at);
                    }
                }
                when
            }
        }
    }

    pub(super) fn tick(&mut self, now_ms: u64) {
        if self.armed && now_ms >= self.down_seen_ms.saturating_add(PEER_LOST_MS) {
            self.disarm();
            // Announce again, as after a restart: the host takes a new `model` line for one
            // and probes 91:1 again, so the extension re-arms once it answers.
            self.step = Self::first(self.profile.startup);
            self.ready_at = None;
            self.announce = Announce::Full;
            self.identity_at = now_ms;
        }
        let Some(deadline) = self.wait_deadline() else {
            return;
        };
        if now_ms < deadline {
            return;
        }
        let result = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Result,
                ..
            })
        );
        let report = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Report,
                ..
            })
        );
        let event = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Event,
                ..
            })
        );
        let service91_report = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Service91Report,
                ..
            })
        );
        let partial = self.rx_len > 0;
        self.phase = Phase::Idle;
        self.rx_len = 0;
        // An invalid byte or an overflow already emptied the buffer and raised discard.
        // Only CR clears that. A deadline must not turn the rest of the line into a command.
        self.discard = self.discard || partial;
        if result {
            self.owe = Owe::None;
        }
        if report {
            self.pending_report = None;
        }
        if event && self.event_sends >= EVENT_TRIES {
            self.pop_event();
        }
        if service91_report {
            self.service91_pending = None;
        }
        self.commission_unanswered();
    }

    fn wait_deadline(&self) -> Option<u64> {
        match self.phase {
            Phase::Await(Wait::Ack { deadline, .. } | Wait::Down { deadline }) => Some(deadline),
            Phase::Idle => None,
        }
    }
}
