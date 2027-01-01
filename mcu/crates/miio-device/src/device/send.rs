//! Spontaneous reports, identity and polling. [`Device::poll_tx`] sends
//! pending command replies first through `downlink.rs`.

use super::{Device, IdentityLine, Phase, Query, SentLine, Wait};
use crate::profile::Startup;
use crate::profile::{Profile, RadioInfo};
use crate::service91::{
    Service91Report,
    access::{CURVE_REPORT, FAULT_REPORT},
};
use crate::text::{Writer, write_line};
use crate::wire_value::{WireValue, write_csv, write_value};
use crate::{
    DeviceState, EXTENSION_SERVICE, POLL_MS, REPLY_MS, SERVICE91_REPORT_MIN_MS, TIME_RETRY_MS,
};

// The factory radio traces sample polls every 20 ms. A task
// delayed within that slot must retain its phase for the next poll.
const FACTORY_SLOT_MS: u64 = 20;

impl Device {
    pub(super) fn send_model(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, IdentityLine::Model) || now_ms < self.identity_at {
            return None;
        }
        let n = write_line(out, |w| {
            w.str("model ")?;
            w.str(self.profile.model)
        })?;
        self.arm_ack(now_ms, SentLine::Model);
        Some(n)
    }

    /// `ble_config set 1182 <version>`, as the stock MCU sends it between `model` and
    /// `mcu_version`. Without digits the version field is left out.
    pub(super) fn send_ble_config(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, IdentityLine::BleConfig) || now_ms < self.identity_at {
            return None;
        }
        let version = self.version;
        let n = write_line(out, |w| {
            w.str("ble_config set ")?;
            match self.profile.startup {
                Startup::BleBeforeVersion(id) | Startup::VersionFirst { ble: Some(id), .. } => {
                    w.u16(id)?;
                }
                Startup::VersionFirst { ble: None, .. } => return Err(()),
                Startup::VersionThenBleRevision(id, revision) => {
                    w.u16(id)?;
                    w.sp()?;
                    return crate::Number::Revision(revision).write(w);
                }
            }
            if let Some(digits) = version {
                w.sp()?;
                w.digits(digits)?;
            }
            Ok(())
        })?;
        self.arm_ack(now_ms, SentLine::BleConfig);
        Some(n)
    }

    pub(super) fn send_version(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, IdentityLine::Version) || now_ms < self.identity_at {
            return None;
        }
        let digits = self.version?;
        let n = write_line(out, |w| {
            w.str("mcu_version ")?;
            w.digits(digits)
        })?;
        self.arm_ack(now_ms, SentLine::Version);
        Some(n)
    }

    /// `restore`: the stock MCU sends it for the two-key network reset and the factory reset;
    /// the ESP32 answers `ok`. Up to [`crate::RESTORE_TRIES`] sends until one is acknowledged.
    pub(super) fn send_restore(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if self.restore_left == 0 || !matches!(self.step, IdentityLine::Ready) {
            return None;
        }
        let n = write_line(out, |w| w.str("restore"))?;
        self.restore_left = self.restore_left.saturating_sub(1);
        self.arm_ack(now_ms, SentLine::Restore);
        Some(n)
    }

    /// `event_occured <siid> <eiid>`, the stock spelling. The ESP32 answers `ok` once queued.
    pub(super) fn send_event(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if self.event_count == 0 || !matches!(self.step, IdentityLine::Ready) {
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
        self.arm_ack(now_ms, SentLine::Event);
        Some(n)
    }

    pub(super) fn send_poll(
        &mut self,
        now_ms: u64,
        powered: bool,
        out: &mut [u8],
    ) -> Option<usize> {
        if !matches!(self.step, IdentityLine::Ready) || now_ms < self.next_poll_ms() {
            return None;
        }
        let n = write_line(out, |w| w.str("get_down"))?;
        let period = if powered {
            self.profile
                .active_poll_ms
                .unwrap_or(self.profile.factory_poll_ms)
        } else {
            self.profile.factory_poll_ms
        };
        // A probe can select the extended cadence in the reply to this poll.
        // A redraw can span several control passes. Advance from the
        // scheduled instant, unless a whole slot was lost to other traffic.
        // In that case restart here without a catch-up burst.
        let base =
            if !self.extended && now_ms.saturating_sub(self.factory_poll_at) < FACTORY_SLOT_MS {
                self.factory_poll_at
            } else {
                now_ms
            };
        self.factory_poll_at = base.saturating_add(period);
        self.extended_poll_at = now_ms.saturating_add(POLL_MS);
        self.arm(Wait::Down {
            deadline: now_ms.saturating_add(REPLY_MS),
        });
        Some(n)
    }

    pub(super) fn send_report(
        &mut self,
        now_ms: u64,
        view: &DeviceState,
        out: &mut [u8],
    ) -> Option<usize> {
        if !matches!(self.step, IdentityLine::Ready)
            || !self.publishes()
            || now_ms < self.report_retry_at
        {
            return None;
        }
        self.report_retry_owed = false;
        if !self.extended {
            return self.send_factory(now_ms, view, out);
        }
        let n = write_line(out, |w| {
            w.str("properties_changed")?;
            if !write_report(w, view, self.profile, self.reported.as_ref())? {
                return Err(());
            }
            Ok(())
        })?;
        self.pending_report = Some(*view);
        self.arm_ack(now_ms, SentLine::Report);
        Some(n)
    }

    /// Drop the acknowledgement baseline when a reading disappears or its
    /// sensor changes. A delayed ACK must not restore the retired baseline.
    pub(super) fn forget_unavailable_particles(&mut self, view: &DeviceState) {
        let sensor_changed = self.service91_report_kind != view.service91.sensor_kind;
        self.service91_report_kind = view.service91.sensor_kind;
        if self.extended && (sensor_changed || view.model_state.coarse.is_none()) {
            for state in self
                .reported
                .iter_mut()
                .chain(self.pending_report.iter_mut())
            {
                state.model_state.coarse = None;
            }
        }
        for report in
            core::iter::once(&mut self.service91_reported).chain(self.service91_pending.as_mut())
        {
            if sensor_changed || view.service91.particles.pm1.is_none() {
                report.pm1 = None;
            }
            if sensor_changed || view.service91.particles.pm10.is_none() {
                report.pm10 = None;
            }
        }
    }

    /// `properties_changed` with the service 91 values that changed, on a line of its own, while
    /// extended and never closer than [`SERVICE91_REPORT_MIN_MS`].
    pub(super) fn send_service91_report(
        &mut self,
        now_ms: u64,
        view: &DeviceState,
        out: &mut [u8],
    ) -> Option<usize> {
        self.service91_report_checked = now_ms;
        if !self.extended
            || !matches!(self.step, IdentityLine::Ready)
            || now_ms < self.service91_report_at
        {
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
            let [(_, pm1), (_, pm10)] = crate::PARTICLE_REPORT_IDS;
            for (piid, value) in [
                (FAULT_REPORT.1, due.faults),
                (pm1, due.pm1),
                (pm10, due.pm10),
            ] {
                if let Some(value) = value {
                    w.sp()?;
                    w.u16(EXTENSION_SERVICE)?;
                    w.sp()?;
                    w.u16(piid)?;
                    w.sp()?;
                    w.u16(value)?;
                }
            }
            if let Some(fields) = curve {
                w.sp()?;
                w.u16(EXTENSION_SERVICE)?;
                w.sp()?;
                w.u16(CURVE_REPORT.1)?;
                w.sp()?;
                write_csv(w, &fields)?;
            }
            Ok(())
        })?;
        self.curve_owed = false;
        self.service91_pending = Some(due);
        self.service91_report_at = now_ms.saturating_add(SERVICE91_REPORT_MIN_MS);
        self.arm_ack(now_ms, SentLine::Service91Report);
        Some(n)
    }

    /// Optional factory queries never take priority over a poll or reply.
    pub(super) fn send_query(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, IdentityLine::Ready) || now_ms < self.time_at {
            return None;
        }
        let (text, sent, next) = match self.query {
            Query::Mac => (
                "mac",
                SentLine::Mac,
                if self.profile.radio_info == RadioInfo::MacAndCountry {
                    Query::Country
                } else {
                    Query::Net
                },
            ),
            Query::Country => ("country_code", SentLine::Country, Query::Net),
            Query::Net => ("net", SentLine::Net, Query::Time),
            Query::Time => {
                if self.profile.radio_info != RadioInfo::Clock
                    || self.net != Some(crate::NetState::Cloud)
                {
                    self.time_at = u64::MAX;
                    return None;
                }
                ("time posix", SentLine::Time, Query::Time)
            }
        };
        let n = write_line(out, |w| w.str(text))?;
        self.time_at = if self.query == Query::Time {
            now_ms.saturating_add(TIME_RETRY_MS)
        } else {
            now_ms
        };
        self.query = next;
        self.arm_ack(now_ms, sent);
        Some(n)
    }

    fn arm(&mut self, wait: Wait) {
        self.phase = Phase::Await(wait);
    }

    pub(super) fn arm_ack(&mut self, now_ms: u64, kind: SentLine) {
        self.arm(Wait::SentLine {
            kind,
            deadline: now_ms.saturating_add(REPLY_MS),
        });
    }
}

pub(super) fn write_property(
    writer: &mut Writer<'_>,
    (siid, piid): crate::profile::Address,
    value: WireValue,
) -> Result<(), ()> {
    writer.sp()?;
    writer.u16(siid)?;
    writer.sp()?;
    writer.u16(piid)?;
    writer.sp()?;
    write_value(writer, value)
}

fn write_report(
    writer: &mut Writer<'_>,
    view: &DeviceState,
    profile: &Profile,
    previous: Option<&DeviceState>,
) -> Result<bool, ()> {
    let mut any = false;
    profile.reports().try_for_each(|&(key, field)| {
        let value = profile.value(field, view);
        if previous.is_some_and(|p| profile.value(field, p) == value) {
            return Ok(());
        }
        if let Some(value) = value {
            write_property(writer, key, value)?;
            any = true;
        }
        Ok::<(), ()>(())
    })?;
    Ok(any)
}
