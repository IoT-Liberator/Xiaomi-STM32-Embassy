//! From the bytes of the UART to lines, and what each line changes: a command of the host, or its
//! answer to a line of ours. [`Device::push`] calls it. A response to `get_down`
//! goes to `downlink.rs` for dispatch and reply.

use super::{Device, DueReply, IdentityLine, IdentityScope, Phase, SentLine, Wait};
use crate::line::{self, Parsed};
use crate::profile::Startup;
use crate::service91::service91_merge;
use crate::{
    CommissioningAnswer, EVENT_TRIES, HOST_GAP_MS, IDENTITY_RETRY_MS, LINE_MAX, REPORT_RETRY_MS,
    TIME_QUERY_MS,
};

impl Device {
    /// A UART error can remove a byte anywhere in the current line. Even
    /// with an empty prefix, a valid-looking suffix must be discarded through CR.
    pub fn receive_error(&mut self) {
        self.rx_len = 0;
        self.discard = true;
        self.after_cr = false;
    }

    pub(super) fn ingest(&mut self, now_ms: u64, byte: u8) {
        // One LF immediately after CR is the terminator. A later LF is a foreign byte.
        if self.after_cr {
            self.after_cr = false;
            if byte == b'\n' {
                return;
            }
        }
        if byte == b'\r' {
            if !self.discard {
                self.finish_line(now_ms);
            }
            self.rx_len = 0;
            self.discard = false;
            self.after_cr = true;
            return;
        }
        // Printable ASCII only. Backspace, DEL, and any other control byte poison the
        // line through the next CR. They do not edit the buffer.
        if self.discard || !(32..=126).contains(&byte) || self.rx_len == LINE_MAX {
            self.receive_error();
            return;
        }
        if let Some(slot) = self.rx.get_mut(self.rx_len) {
            *slot = byte;
            self.rx_len = self.rx_len.saturating_add(1);
        }
    }

    fn finish_line(&mut self, now_ms: u64) {
        let bytes = self.rx.get(..self.rx_len).unwrap_or_default();
        // A delayed ACK belongs to a previous exchange. Leave the poll
        // open for its downlink without refreshing the host's deadline.
        if matches!(self.phase, Phase::Await(Wait::Down { .. }))
            && !bytes.trim_ascii_start().starts_with(b"down ")
        {
            return;
        }
        let parsed = line::parse(bytes);
        self.on_line(now_ms, &parsed);
    }

    fn on_line(&mut self, now_ms: u64, parsed: &Parsed) {
        // A query, report or event can occupy the link across a poll
        // deadline. Start the next quiet interval at the actual exchange
        // boundary so the overdue poll cannot shorten the following one.
        if !self.extended
            && self.ready_at.is_some()
            && matches!(self.phase, Phase::Await(Wait::SentLine { .. }))
        {
            self.factory_poll_at = self.factory_poll_at.max(now_ms);
        }
        match self.phase {
            Phase::Await(Wait::Down { .. }) => {
                self.phase = Phase::Idle;
                // Behind a gap there may be another host: it starts, or it was replaced.
                if self.ready_at.is_none() || now_ms.saturating_sub(self.heard_ms) > HOST_GAP_MS {
                    self.ready_at = Some(now_ms);
                }
                self.heard_ms = now_ms;
                self.accept_down(parsed, None);
            }
            Phase::Await(Wait::SentLine {
                kind: kind @ (SentLine::Net | SentLine::Time | SentLine::Mac | SentLine::Country),
                ..
            }) => {
                self.phase = Phase::Idle;
                self.accept_query(kind, now_ms);
            }
            Phase::Await(Wait::SentLine {
                kind: SentLine::CommissioningAnswer,
                ..
            }) => {
                self.phase = Phase::Idle;
                let outcome = match parsed {
                    Parsed::Ok => Some(CommissioningAnswer::Accepted),
                    Parsed::Error => Some(CommissioningAnswer::Refused),
                    _ => None,
                };
                if let Some(outcome) = outcome {
                    self.commission = None;
                    self.commission_outcome = Some(outcome);
                } else {
                    self.commission_unanswered();
                }
            }
            Phase::Await(Wait::SentLine { kind, .. }) => {
                self.phase = Phase::Idle;
                self.accept_ack(now_ms, kind, matches!(parsed, Parsed::Ok));
            }
            Phase::Idle => {}
        }
    }

    fn accept_ack(&mut self, now_ms: u64, kind: SentLine, good: bool) {
        match kind {
            SentLine::Restore => {
                if good {
                    self.restore_left = 0;
                }
            }
            SentLine::Echo | SentLine::Model | SentLine::BleConfig | SentLine::Version => {
                if good {
                    // Each identity line advances only on its own `ok`.
                    self.step = match (self.announce, kind, self.profile.startup) {
                        (IdentityScope::One, _, _) => IdentityLine::Ready,
                        (_, SentLine::Echo, _) => IdentityLine::Model,
                        (_, SentLine::Model, Startup::BleBeforeVersion(_)) => {
                            IdentityLine::BleConfig
                        }
                        (_, SentLine::Model, _)
                        | (_, SentLine::BleConfig, Startup::BleBeforeVersion(_))
                            if self.version.is_some() =>
                        {
                            IdentityLine::Version
                        }
                        (
                            _,
                            SentLine::Model | SentLine::Version,
                            Startup::VersionFirst { ble: Some(_), .. }
                            | Startup::VersionThenBleRevision(..),
                        ) => IdentityLine::BleConfig,
                        _ => IdentityLine::Ready,
                    };
                    if matches!(self.step, IdentityLine::Ready) {
                        self.announce = IdentityScope::Full;
                    }
                    self.identity_at = now_ms;
                } else {
                    self.identity_at = now_ms.saturating_add(IDENTITY_RETRY_MS);
                }
            }
            SentLine::Report => {
                if good {
                    if self.extended {
                        self.reported = self.pending_report;
                    } else {
                        self.factory.acknowledge();
                    }
                } else {
                    // Refused (`error`, or no answer): the same line would be refused again at
                    // once, so wait before the next one.
                    self.report_retry_at = now_ms.saturating_add(REPORT_RETRY_MS);
                    self.report_retry_owed = true;
                }
                self.pending_report = None;
            }
            SentLine::Service91Report => {
                if good && let Some(sent) = self.service91_pending {
                    service91_merge(&mut self.service91_reported, sent);
                } else {
                    self.service91_report_at = now_ms.saturating_add(REPORT_RETRY_MS);
                }
                self.service91_pending = None;
            }
            SentLine::Result => {
                self.owe = DueReply::None;
                if good {
                    // The factory radio normally gets one 100 ms command
                    // slot in addition to the quiet poll interval. Keep the
                    // fast reply and adjust only the next command poll.
                    if !self.extended {
                        self.factory_poll_at = self
                            .factory_poll_at
                            .saturating_add(self.profile.command_slot_ms);
                    }
                }
            }
            SentLine::Event => {
                if good || self.event_sends >= EVENT_TRIES {
                    self.pop_event();
                }
            }
            SentLine::Mac
            | SentLine::Country
            | SentLine::Net
            | SentLine::Time
            | SentLine::CommissioningAnswer => {}
        }
    }

    // Bind each reply to its request. A numeric MAC must never set the clock.
    fn accept_query(&mut self, kind: SentLine, now_ms: u64) {
        let reply = self.rx.get(..self.rx_len).unwrap_or_default();
        match kind {
            SentLine::Net => {
                if let Parsed::DownNet(state) = line::net_token(reply) {
                    self.network_changed(state);
                }
            }
            SentLine::Country => {
                if let [a, b] = reply
                    && a.is_ascii_uppercase()
                    && b.is_ascii_uppercase()
                {
                    self.country = u16::from_be_bytes([*a, *b]);
                }
            }
            SentLine::Time if line::decimal(reply).is_some_and(|posix| posix > 0) => {
                self.time_at = now_ms.saturating_add(TIME_QUERY_MS);
            }
            _ => {}
        }
    }
}
