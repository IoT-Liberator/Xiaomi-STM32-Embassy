//! One function for each kind of line the device sends. Each returns `None` while its line is not
//! due. [`Device::poll_tx`] calls them in order.

use super::{Ack, Device, Owe, Phase, Query, Step, Wait};
use crate::profile::{Properties, Startup};
use crate::reply::{write_get, write_report, write_set};
use crate::service91::Service91Report;
use crate::text::{Writer, write_line};
use crate::wire_value::write_csv;
use crate::{EXT_SIID, POLL_MS, REPLY_MS, SERVICE91_REPORT_MIN_MS, TIME_RETRY_MS, View};

impl Device {
    pub(super) fn send_owed(&mut self, now_ms: u64, view: &View, out: &mut [u8]) -> Option<usize> {
        if matches!(self.owe, Owe::None) {
            return None;
        }
        let mut writer = Writer::new(out);
        if matches!(self.owe, Owe::Unknown) {
            writer.str("error \"command error\" -5001").ok()?;
        } else {
            writer.str("result").ok()?;
        }
        match self.owe {
            Owe::Get { n, id } => write_get(&mut writer, n, &id, view, self.profile).ok()?,
            Owe::Set { n, prop, code, .. } => write_set(&mut writer, n, &prop, &code).ok()?,
            Owe::Action {
                siid, aiid, code, ..
            } => {
                writer.sp().ok()?;
                writer.u16(siid).ok()?;
                writer.sp().ok()?;
                writer.u16(aiid).ok()?;
                writer.sp().ok()?;
                writer.i32(code).ok()?;
            }
            Owe::Unknown => {}
            Owe::None => return None,
        }
        writer.cr().ok()?;
        let n = writer.len();
        self.arm(Wait::Ack {
            kind: Ack::Result,
            deadline: now_ms.saturating_add(REPLY_MS),
        });
        Some(n)
    }

    pub(super) fn send_model(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Model) || now_ms < self.identity_at {
            return None;
        }
        let n = write_line(out, |w| {
            w.str("model ")?;
            w.str(self.profile.model)
        })?;
        self.arm_ack(now_ms, Ack::Model);
        Some(n)
    }

    /// `ble_config set 1182 <version>`, as the stock MCU sends it between `model` and
    /// `mcu_version`. Without digits the version field is left out.
    pub(super) fn send_ble_config(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::BleConfig) || now_ms < self.identity_at {
            return None;
        }
        let version = self.version;
        let n = write_line(out, |w| {
            w.str("ble_config set ")?;
            w.u16(match self.profile.startup {
                Startup::Legacy(id) | Startup::VersionFirst { ble: Some(id), .. } => id,
                Startup::VersionFirst { ble: None, .. } => return Err(()),
            })?;
            if let Some(digits) = version {
                w.sp()?;
                w.digits(digits)?;
            }
            Ok(())
        })?;
        self.arm_ack(now_ms, Ack::BleConfig);
        Some(n)
    }

    pub(super) fn send_version(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Version) || now_ms < self.identity_at {
            return None;
        }
        let digits = self.version?;
        let n = write_line(out, |w| {
            w.str("mcu_version ")?;
            w.digits(digits)
        })?;
        self.arm_ack(now_ms, Ack::Version);
        Some(n)
    }

    /// `restore`: the stock MCU sends it for the two-key network reset and the factory reset;
    /// the ESP32 answers `ok`. Up to [`crate::RESTORE_TRIES`] sends until one is acknowledged.
    pub(super) fn send_restore(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if self.restore_left == 0 || !matches!(self.step, Step::Ready) {
            return None;
        }
        let n = write_line(out, |w| w.str("restore"))?;
        self.restore_left = self.restore_left.saturating_sub(1);
        self.arm_ack(now_ms, Ack::Restore);
        Some(n)
    }

    /// `event_occured <siid> <eiid>`, the stock spelling. The ESP32 answers `ok` once queued.
    pub(super) fn send_event(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if self.event_count == 0 || !matches!(self.step, Step::Ready) {
            return None;
        }
        let (siid, eiid) = self.events.first().copied()?;
        let n = write_line(out, |w| {
            w.str("event_occured ")?;
            w.u16(siid)?;
            w.sp()?;
            w.u16(eiid)
        })?;
        self.event_sends = self.event_sends.saturating_add(1);
        self.arm_ack(now_ms, Ack::Event);
        Some(n)
    }

    pub(super) fn send_poll(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Ready) || now_ms < self.next_poll {
            return None;
        }
        let n = write_line(out, |w| w.str("get_down"))?;
        self.next_poll = now_ms.saturating_add(POLL_MS);
        self.arm(Wait::Down {
            deadline: now_ms.saturating_add(REPLY_MS),
        });
        Some(n)
    }

    pub(super) fn send_report(
        &mut self,
        now_ms: u64,
        view: &View,
        out: &mut [u8],
    ) -> Option<usize> {
        if !matches!(self.step, Step::Ready) || now_ms < self.report_retry_at {
            return None;
        }
        self.report_retry_owed = false;
        // Compare only the values the peer actually acknowledged. A mapped
        // tachometer, for example, is reported even though v17 only reads it.
        let part = match self.profile.properties {
            Properties::V17 => {
                let part = view.report_part();
                if self.reported == Some(part) {
                    return None;
                }
                part
            }
            Properties::Mapped(base, extra) => {
                if let Some(previous) = &self.reported
                    && base.iter().chain(extra).all(|&(_, field)| {
                        self.profile.value(field, previous) == self.profile.value(field, view)
                    })
                {
                    return None;
                }
                *view
            }
        };
        let n = write_line(out, |w| {
            w.str("properties_changed")?;
            if !write_report(w, view, self.profile)? {
                return Err(());
            }
            Ok(())
        })?;
        self.pending_report = Some(part);
        self.arm_ack(now_ms, Ack::Report);
        Some(n)
    }

    /// `properties_changed` with the service 91 values that changed, on a line of its own, while
    /// armed and never closer than [`SERVICE91_REPORT_MIN_MS`].
    pub(super) fn send_service91_report(
        &mut self,
        now_ms: u64,
        view: &View,
        out: &mut [u8],
    ) -> Option<usize> {
        self.service91_report_checked = now_ms;
        if !self.armed || !matches!(self.step, Step::Ready) || now_ms < self.service91_report_at {
            return None;
        }
        let now = view.service91.report();
        let mut due = Service91Report {
            faults: now
                .faults
                .filter(|v| self.service91_reported.faults != Some(*v)),
            pm1: now.pm1.filter(|v| self.service91_reported.pm1 != Some(*v)),
            pm10: now
                .pm10
                .filter(|v| self.service91_reported.pm10 != Some(*v)),
            curve: now
                .curve
                .filter(|v| self.service91_reported.curve != Some(*v)),
        };
        if self.curve_owed {
            due.curve = now.curve;
        }
        if due == Service91Report::default() {
            self.curve_owed = false;
            return None;
        }
        // The curve goes out with its running values.
        let curve = due.curve.and(view.service91.curve);
        let n = write_line(out, |w| {
            w.str("properties_changed")?;
            for (piid, value) in [(3, due.faults), (10, due.pm1), (11, due.pm10)] {
                if let Some(value) = value {
                    w.sp()?;
                    w.u16(EXT_SIID)?;
                    w.sp()?;
                    w.u16(piid)?;
                    w.sp()?;
                    w.u16(value)?;
                }
            }
            if let Some(fields) = curve {
                w.sp()?;
                w.u16(EXT_SIID)?;
                w.str(" 30 ")?;
                write_csv(w, &fields)?;
            }
            Ok(())
        })?;
        self.curve_owed = false;
        self.service91_pending = Some(due);
        self.service91_report_at = now_ms.saturating_add(SERVICE91_REPORT_MIN_MS);
        self.arm_ack(now_ms, Ack::Service91Report);
        Some(n)
    }

    /// `net` once, then `time posix`. This controller has no use for the time; it asks because
    /// the original firmware does.
    pub(super) fn send_query(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Ready) {
            return None;
        }
        if now_ms < self.time_at {
            return None;
        }
        if self.query == Query::Net {
            let n = write_line(out, |w| w.str("net"))?;
            self.query = Query::Time;
            self.arm_ack(now_ms, Ack::Net);
            self.time_at = now_ms;
            return Some(n);
        }
        let n = write_line(out, |w| w.str("time posix"))?;
        self.time_at = now_ms.saturating_add(TIME_RETRY_MS);
        self.arm_ack(now_ms, Ack::Time);
        Some(n)
    }

    fn arm(&mut self, wait: Wait) {
        self.phase = Phase::Await(wait);
    }

    pub(super) fn arm_ack(&mut self, now_ms: u64, kind: Ack) {
        self.arm(Wait::Ack {
            kind,
            deadline: now_ms.saturating_add(REPLY_MS),
        });
    }
}
