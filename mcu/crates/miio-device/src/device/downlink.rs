//! A reply to `get_down` arrives as a parsed line from `receive.rs`.
//! `accept_down` records the command. `send_owed` writes its result at the
//! next transmit poll. A GET reads the current view at that point.
//! The host supplies the same view to GET and change reports through
//! `build_property_state` in `link-service/src/host_link/property_state.rs`.
//! `../service91.rs` selects extension values and `../wire_value.rs` encodes
//! them. For the source of 91:5 see `mcu/crates/link-service/src/firmware_version.rs`.

use super::{Device, DueReply, IdentityLine, IdentityScope, SentLine, UpdateFw};
use crate::line::Parsed;
use crate::profile::Profile;
use crate::range;
use crate::service91::service91_value;
use crate::text::Writer;
use crate::wire_value::{WireValue, write_value};
use crate::{
    BATCH_MAX, DeviceState, EXTENSION_SERVICE, NetState, PropertyWrite, TEXT_MAX, code,
    service91_listed,
};

impl Device {
    pub(super) fn accept_down(&mut self, parsed: &Parsed, delegated_line: Option<&[u8]>) {
        self.air_request = matches!(parsed, Parsed::AirGet(_) | Parsed::AirSet(..));
        match *parsed {
            Parsed::AirGet(piid) => {
                let mut id = [(0, 0); BATCH_MAX];
                id[0] = (EXTENSION_SERVICE, piid);
                self.owe = DueReply::Get { n: 1, id };
            }
            Parsed::AirSet(item, text) => {
                let mut props = [PropertyWrite::EMPTY; BATCH_MAX];
                props[0] = item;
                self.queue_set(1, &props, text, delegated_line);
            }
            Parsed::DownNet(state) => {
                self.network_changed(state);
            }
            Parsed::DownUpdating(percent) => {
                self.network_changed(NetState::Updating);
                self.progress.note(percent);
            }
            Parsed::DownGet { n, id } => {
                self.owe = DueReply::Get { n, id };
            }
            Parsed::RangeGet(query) => self.owe = DueReply::Range(query),
            Parsed::DownSet { n, ref prop, text } => {
                self.queue_set(n, prop, text, delegated_line);
            }
            Parsed::DownAction { siid, aiid } => {
                self.owe = DueReply::Action {
                    siid,
                    aiid,
                    code: code::UNKNOWN,
                    settled: false,
                };
            }
            Parsed::DownModelReq => {
                self.step = IdentityLine::Model;
                self.announce = IdentityScope::One;
            }
            Parsed::DownVersionReq => {
                if self.version.is_some() {
                    self.step = IdentityLine::Version;
                    self.announce = IdentityScope::One;
                }
            }
            Parsed::DownUnknown => {
                self.owe = DueReply::Unknown;
            }
            Parsed::DownUpdateFw(worded) if !worded || self.profile().takes_update_words => {
                self.update = UpdateFw::Requested;
                self.owe = DueReply::None;
            }
            Parsed::DownNone
            | Parsed::Ok
            | Parsed::Error
            | Parsed::Other
            | Parsed::DownUpdateFw(_) => {}
        }
    }

    pub(super) fn send_owed(
        &mut self,
        now_ms: u64,
        view: &DeviceState,
        out: &mut [u8],
    ) -> Option<usize> {
        let profile = self.profile;
        self.write_owed(
            now_ms,
            out,
            |siid, piid| lookup(siid, piid, view, profile),
            |query| {
                if view.service91.capabilities & range::CAPABILITY == 0 {
                    return Err(code::UNKNOWN);
                }
                profile.range(query, view)
            },
        )
    }

    pub(super) fn write_owed(
        &mut self,
        now_ms: u64,
        out: &mut [u8],
        mut lookup: impl FnMut(u16, u16) -> Result<WireValue, i32>,
        domain: impl FnOnce(range::Query) -> Result<range::Domain, i32>,
    ) -> Option<usize> {
        let mut writer = Writer::new(out);
        match self.owe {
            DueReply::None => return None,
            DueReply::Range(_) => {}
            DueReply::Unknown => writer.str("error \"command error\" -5001").ok()?,
            _ => writer.str("result").ok()?,
        }
        match self.owe {
            DueReply::Get { n, id } => {
                // A partial GET can omit the probe. Only a serialized 91:1
                // establishes the extension session.
                if write_get(&mut writer, n, &id, &mut lookup).ok()? {
                    if !self.extended {
                        self.reported = None;
                    }
                    self.extended = true;
                    self.ever_armed = true;
                }
            }
            DueReply::Range(query) => range::write(&mut writer, query, |query| {
                if !self.extended {
                    return Err(code::FAILED);
                }
                domain(query)
            })
            .ok()?,
            DueReply::Hex {
                piid,
                ref bytes,
                len,
            } => {
                let value = bytes.get(..usize::from(len))?;
                writer.str(" 91 ").ok()?;
                writer.u16(piid).ok()?;
                writer.str(" 0 \"").ok()?;
                crate::wire_value::hex_fixed(&mut writer, value).ok()?;
                writer.str("\"").ok()?;
            }
            DueReply::Set { n, prop, code, .. } => write_set(&mut writer, n, &prop, &code).ok()?,
            DueReply::Action {
                siid, aiid, code, ..
            } => {
                writer.sp().ok()?;
                writer.u16(siid).ok()?;
                writer.sp().ok()?;
                writer.u16(aiid).ok()?;
                writer.sp().ok()?;
                writer.i32(code).ok()?;
            }
            DueReply::Unknown | DueReply::None => {}
        }
        writer.cr().ok()?;
        let n = writer.len();
        self.arm_ack(now_ms, SentLine::Result);
        Some(n)
    }
}

/// Service 91 is shared. Only the 3H uses the EEPROM-backed property list.
pub(super) fn lookup(
    siid: u16,
    piid: u16,
    view: &DeviceState,
    profile: &Profile,
) -> Result<WireValue, i32> {
    if siid == EXTENSION_SERVICE && service91_listed(piid) {
        return service91_value(siid, piid, &view.service91).ok_or(code::FAILED);
    }
    profile.read((siid, piid), view)
}

/// Return whether the reply includes the service 91 version.
fn write_get(
    writer: &mut Writer<'_>,
    n: u8,
    id: &[(u16, u16); BATCH_MAX],
    lookup: &mut impl FnMut(u16, u16) -> Result<WireValue, i32>,
) -> Result<bool, ()> {
    let mut probed = false;
    let mut index = 0usize;
    while index < usize::from(n) {
        let (siid, piid) = *id.get(index).ok_or(())?;
        let mark = writer.len();
        let written = write_get_one(writer, siid, piid, lookup(siid, piid));
        // One byte stays free for the CR. Entries that do not fit are left out; the ESP32
        // keeps its own pending status (-4004) for them, as with the stock 300-byte buffer.
        if written.is_err() || writer.room() == 0 {
            writer.rewind(mark);
            break;
        }
        probed |= written.unwrap_or(false) && (siid, piid) == (EXTENSION_SERVICE, 1);
        index = index.saturating_add(1);
    }
    Ok(probed)
}

fn write_get_one(
    writer: &mut Writer<'_>,
    siid: u16,
    piid: u16,
    value: Result<WireValue, i32>,
) -> Result<bool, ()> {
    writer.sp()?;
    writer.u16(siid)?;
    writer.sp()?;
    writer.u16(piid)?;
    writer.sp()?;
    match value {
        Ok(spell) => {
            writer.i32(code::OK)?;
            writer.sp()?;
            write_value(writer, spell)?;
            Ok(true)
        }
        Err(status) => {
            writer.i32(status)?;
            Ok(false)
        }
    }
}

impl Device {
    fn queue_set(
        &mut self,
        n: u8,
        prop: &[PropertyWrite; BATCH_MAX],
        text: (u16, u16, u8),
        delegated_line: Option<&[u8]>,
    ) {
        self.text_index = text.2;
        let (start, end) = (usize::from(text.0), usize::from(text.1));
        let bytes = delegated_line
            .unwrap_or(&self.rx)
            .get(start..end)
            .unwrap_or_default();
        let len = bytes.len().min(TEXT_MAX);
        self.text_complete = bytes.len() <= TEXT_MAX;
        if let (Some(dst), Some(src)) = (self.text.get_mut(..len), bytes.get(..len)) {
            dst.copy_from_slice(src);
        }
        self.text_len = u8::try_from(len).unwrap_or(0);
        self.owe = DueReply::Set {
            n,
            prop: *prop,
            code: [code::UNKNOWN; BATCH_MAX],
            settled: false,
        };
    }
}

pub(super) fn write_set(
    writer: &mut Writer<'_>,
    n: u8,
    prop: &[PropertyWrite; BATCH_MAX],
    code: &[i32; BATCH_MAX],
) -> Result<(), ()> {
    let mut index = 0usize;
    while index < usize::from(n) {
        let item = prop.get(index).ok_or(())?;
        let status = code.get(index).copied().unwrap_or(code::UNKNOWN);
        writer.sp()?;
        writer.u16(item.siid)?;
        writer.sp()?;
        writer.u16(item.piid)?;
        writer.sp()?;
        writer.i32(status)?;
        index = index.saturating_add(1);
    }
    Ok(())
}
