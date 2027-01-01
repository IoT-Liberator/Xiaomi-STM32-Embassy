//! Shared extension replies for a link whose poll schedule belongs to another
//! transport. No delegated operation schedules any of the stock MIIO exchanges.
use super::{Device, DueReply, IdentityLine, Phase, downlink};
use crate::{
    DeviceState, EXTENSION_SERVICE, code,
    line::{Parsed, parse},
    range,
    text::Writer,
    wire_value::WireValue,
};

impl Device {
    /// Age the extension on an idle visit, or renew it after the outer
    /// scheduler has accepted a complete reply to its own command poll.
    pub fn delegated_peer(&mut self, now_ms: u64, downlink: bool) {
        self.tick(now_ms);
        if downlink {
            self.ready_at.get_or_insert(now_ms);
            self.heard_ms = now_ms;
            self.step = IdentityLine::Ready;
        }
    }

    /// Prepare a command from a solicited, complete downlink. The caller
    /// remains responsible for ordinary OEM commands and their scheduling.
    pub fn delegated_command(&mut self, line: &[u8], reply: &mut [u8]) -> Option<Result<(), i32>> {
        let parsed = parse(line);
        match &parsed {
            Parsed::AirGet(_) | Parsed::AirSet(..) | Parsed::RangeGet(_) => {}
            Parsed::DownGet { n, id }
                if id
                    .iter()
                    .take(usize::from(*n))
                    .any(|&(s, _)| s == EXTENSION_SERVICE) => {}
            Parsed::DownSet { n, prop, .. }
                if prop
                    .iter()
                    .take(usize::from(*n))
                    .any(|item| item.siid == EXTENSION_SERVICE) => {}
            _ => return None,
        }
        self.accept_down(&parsed, Some(line));
        if let DueReply::Set { n, prop, .. } = &self.owe {
            // Reserve enough for any property status before applying SETs.
            let mut writer = Writer::new(reply);
            if writer.str("result").is_err()
                || downlink::write_set(&mut writer, *n, prop, &[-5001; crate::BATCH_MAX]).is_err()
                || writer.cr().is_err()
            {
                self.owe = DueReply::None;
                return Some(Err(code::FAILED));
            }
        }
        Some(Ok(()))
    }

    /// Render a delegated reply using the shared Service 91 encoder and the
    /// installed OEM contract for other addresses. The outer link owns its ACK.
    pub fn delegated_result(
        &mut self,
        now_ms: u64,
        view: &DeviceState,
        out: &mut [u8],
        mut foreign: impl FnMut(u16, u16) -> Result<WireValue, i32>,
        foreign_range: impl FnOnce(range::Query) -> Result<range::Domain, i32>,
    ) -> Option<usize> {
        let profile = self.profile;
        let result = self.write_owed(
            now_ms,
            out,
            view.service91.capabilities,
            |siid, piid| {
                if siid == EXTENSION_SERVICE {
                    downlink::lookup(siid, piid, view, profile)
                } else {
                    foreign(siid, piid)
                }
            },
            |query| {
                if query.siid == EXTENSION_SERVICE {
                    profile.range(query, view)
                } else {
                    foreign_range(query)
                }
            },
        );
        self.phase = Phase::Idle;
        self.owe = DueReply::None;
        result
    }

    /// An independent Factory schedule may offer one pending extension
    /// notification between exchanges. It never uses the stock scheduler.
    pub fn delegated_notice(
        &mut self,
        now_ms: u64,
        view: &DeviceState,
        out: &mut [u8],
    ) -> Option<usize> {
        self.forget_unavailable_particles(view);
        if !self.extended || !matches!(self.phase, Phase::Idle) {
            return None;
        }
        let written = self
            .send_commission(now_ms, out)
            .or_else(|| self.send_service91_report(now_ms, view, out))?;
        // Factory only offers a notice at its own complete line boundary.
        // Do not carry a truncated ACK from an earlier notice into this slot.
        self.rx_len = 0;
        self.discard = false;
        self.after_cr = true;
        Some(written)
    }
}
