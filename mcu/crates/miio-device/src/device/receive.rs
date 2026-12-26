//! From the bytes of the UART to lines, and what each line changes: a command of the host, or its
//! answer to a line of ours. [`Device::push`] calls it.

use super::{Ack, Announce, Device, Owe, Phase, Step, UpdateFw, Wait};
use crate::line::{self, Parsed};
use crate::profile::Startup;
use crate::service91::service91_merge;
use crate::{
    BATCH, Commission, EVENT_TRIES, EXT_SIID, HOST_GAP_MS, IDENTITY_RETRY_MS, LINE_MAX, NetState,
    REPORT_RETRY_MS, TEXT_MAX, TIME_QUERY_MS, code,
};

impl Device {
    fn note_exchange(&mut self) {
        self.exchanged = true;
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
            self.discard = true;
            self.rx_len = 0;
            return;
        }
        if let Some(slot) = self.rx.get_mut(self.rx_len) {
            *slot = byte;
            self.rx_len = self.rx_len.saturating_add(1);
        }
    }

    fn finish_line(&mut self, now_ms: u64) {
        let parsed = line::parse(self.rx.get(..self.rx_len).unwrap_or_default());
        self.on_line(now_ms, &parsed);
    }

    fn on_line(&mut self, now_ms: u64, parsed: &Parsed) {
        match self.phase {
            Phase::Await(Wait::Down { .. }) => {
                self.phase = Phase::Idle;
                self.down_seen_ms = now_ms;
                // Behind a gap there may be another host: it starts, or it was replaced.
                if self.ready_at.is_none() || now_ms.saturating_sub(self.heard_ms) > HOST_GAP_MS {
                    self.ready_at = Some(now_ms);
                }
                self.heard_ms = now_ms;
                self.accept_down(parsed);
            }
            Phase::Await(Wait::Ack {
                kind: Ack::Net | Ack::Time,
                ..
            }) => {
                self.phase = Phase::Idle;
                self.accept_query(now_ms);
            }
            Phase::Await(Wait::Ack {
                kind: Ack::Commission,
                ..
            }) => {
                self.phase = Phase::Idle;
                let outcome = match parsed {
                    Parsed::Ok => Some(Commission::Accepted),
                    Parsed::Error => Some(Commission::Refused),
                    _ => None,
                };
                if let Some(outcome) = outcome {
                    self.commission = None;
                    self.commission_outcome = Some(outcome);
                    self.note_exchange();
                } else {
                    self.commission_unanswered();
                }
            }
            Phase::Await(Wait::Ack { kind, .. }) => {
                self.phase = Phase::Idle;
                self.accept_ack(now_ms, kind, matches!(parsed, Parsed::Ok));
            }
            Phase::Idle => {}
        }
    }

    fn accept_down(&mut self, parsed: &Parsed) {
        match *parsed {
            Parsed::DownNone => self.note_exchange(),
            Parsed::DownNet(state) => {
                self.net = Some(state);
                self.note_exchange();
            }
            Parsed::DownUpdating(percent) => {
                self.net = Some(NetState::Updating);
                self.progress.note(percent);
                self.note_exchange();
            }
            Parsed::DownGet { n, id } => {
                // Armed from the answer to a read of 91:1 on (`MIIO_EXTENSIONS.md` §2).
                if id
                    .iter()
                    .take(usize::from(n))
                    .any(|&pair| pair == (EXT_SIID, 1))
                {
                    self.armed = true;
                    self.ever_armed = true;
                }
                self.owe = Owe::Get { n, id };
                self.note_exchange();
            }
            Parsed::DownSet { n, prop, text } => {
                self.text_index = text.2;
                let (start, end) = (usize::from(text.0), usize::from(text.1));
                let bytes = self.rx.get(start..end).unwrap_or_default();
                let len = bytes.len().min(TEXT_MAX);
                self.text_complete = bytes.len() <= TEXT_MAX;
                if let (Some(dst), Some(src)) = (self.text.get_mut(..len), bytes.get(..len)) {
                    dst.copy_from_slice(src);
                }
                self.text_len = u8::try_from(len).unwrap_or(0);
                self.owe = Owe::Set {
                    n,
                    prop,
                    code: [code::UNKNOWN; BATCH],
                    settled: false,
                };
                self.note_exchange();
            }
            Parsed::DownAction { siid, aiid } => {
                self.owe = Owe::Action {
                    siid,
                    aiid,
                    code: code::UNKNOWN,
                    settled: false,
                };
                self.note_exchange();
            }
            Parsed::DownModelReq => {
                self.step = Step::Model;
                self.announce = Announce::One;
                self.note_exchange();
            }
            Parsed::DownVersionReq => {
                if self.version.is_some() {
                    self.step = Step::Version;
                    self.announce = Announce::One;
                }
                self.note_exchange();
            }
            Parsed::DownUnknown => {
                self.owe = Owe::Unknown;
                self.note_exchange();
            }
            Parsed::DownUpdateFw(worded) if !worded || self.profile().update_words => {
                self.update = UpdateFw::Requested;
                self.owe = Owe::None;
            }
            Parsed::Ok | Parsed::Error | Parsed::Other | Parsed::DownUpdateFw(_) => {}
        }
    }

    fn accept_ack(&mut self, now_ms: u64, kind: Ack, good: bool) {
        match kind {
            Ack::Restore => {
                if good {
                    self.restore_left = 0;
                    self.note_exchange();
                }
            }
            Ack::Echo | Ack::Model | Ack::BleConfig | Ack::Version => {
                if good {
                    // Each identity line advances only on its own `ok`.
                    self.step = match (self.announce, kind, self.profile.startup) {
                        (Announce::One, _, _) => Step::Ready,
                        (_, Ack::Echo, _) => Step::Model,
                        (_, Ack::Model, Startup::BleBeforeVersion(_)) => Step::BleConfig,
                        (_, Ack::Model, _) | (_, Ack::BleConfig, Startup::BleBeforeVersion(_))
                            if self.version.is_some() =>
                        {
                            Step::Version
                        }
                        (
                            _,
                            Ack::Model | Ack::Version,
                            Startup::VersionFirst { ble: Some(_), .. },
                        ) => Step::BleConfig,
                        _ => Step::Ready,
                    };
                    if matches!(self.step, Step::Ready) {
                        self.announce = Announce::Full;
                    }
                    self.identity_at = now_ms;
                    self.note_exchange();
                } else {
                    self.identity_at = now_ms.saturating_add(IDENTITY_RETRY_MS);
                }
            }
            Ack::Report => {
                if good {
                    self.reported = self.pending_report;
                    self.note_exchange();
                } else {
                    // Refused (`error`, or no answer): the same line would be refused again at
                    // once, so wait before the next one.
                    self.report_retry_at = now_ms.saturating_add(REPORT_RETRY_MS);
                    self.report_retry_owed = true;
                }
                self.pending_report = None;
            }
            Ack::Service91Report => {
                if good && let Some(sent) = self.service91_pending {
                    service91_merge(&mut self.service91_reported, sent);
                    self.note_exchange();
                } else {
                    self.service91_report_at = now_ms.saturating_add(REPORT_RETRY_MS);
                }
                self.service91_pending = None;
            }
            Ack::Result => {
                self.owe = Owe::None;
                if good {
                    self.note_exchange();
                }
            }
            Ack::Event => {
                if good {
                    self.pop_event();
                    self.note_exchange();
                } else if self.event_sends >= EVENT_TRIES {
                    self.pop_event();
                }
            }
            Ack::Net | Ack::Time | Ack::Commission => {}
        }
    }

    /// The answer to `net` (a network token) or `time posix` (decimal seconds; 0 is no time,
    /// v17 `0x0800C7C4`). The time itself is not kept: it only sets when to ask again. Anything
    /// else is ignored.
    fn accept_query(&mut self, now_ms: u64) {
        let reply = self.rx.get(..self.rx_len).unwrap_or_default();
        if let Parsed::DownNet(state) = line::net_token(reply) {
            self.net = Some(state);
            self.note_exchange();
            return;
        }
        match line::decimal(reply) {
            Some(posix) if posix > 0 => {
                self.time_at = now_ms.saturating_add(TIME_QUERY_MS);
                self.note_exchange();
            }
            Some(_) => self.note_exchange(),
            None => {}
        }
    }
}
