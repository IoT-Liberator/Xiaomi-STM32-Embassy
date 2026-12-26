//! A reply to `get_down` arrives as a parsed line from `receive.rs`.
//! `accept_down` records the command. `send_owed` writes its result at the
//! next transmit poll. A GET reads the current view at that point.
//! `service91.rs` selects extension values and `wire_value.rs` encodes them.

use super::{Ack, Announce, Device, Owe, Step, UpdateFw};
use crate::line::Parsed;
use crate::profile::Profile;
use crate::service91::service91_value;
use crate::text::Writer;
use crate::wire_value::{Spell, write_value};
use crate::{BATCH, EXT_SIID, NetState, SetProp, TEXT_MAX, View, code, service91_listed};

impl Device {
    pub(super) fn accept_down(&mut self, parsed: &Parsed) {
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
            Parsed::DownSet { n, ref prop, text } => {
                self.queue_set(n, prop, text);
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
        self.arm_ack(now_ms, Ack::Result);
        Some(n)
    }
}

/// Service 91 is shared. Only the 3H uses the EEPROM-backed property list.
fn lookup(siid: u16, piid: u16, view: &View, profile: &Profile) -> Result<Spell, i32> {
    if siid == EXT_SIID && service91_listed(piid) {
        return service91_value(siid, piid, &view.service91).ok_or(code::FAILED);
    }
    profile.read((siid, piid), view)
}

fn write_get(
    writer: &mut Writer<'_>,
    n: u8,
    id: &[(u16, u16); BATCH],
    view: &View,
    profile: &Profile,
) -> Result<(), ()> {
    let mut index = 0usize;
    while index < usize::from(n) {
        let (siid, piid) = *id.get(index).ok_or(())?;
        let mark = writer.len();
        let written = write_get_one(writer, siid, piid, view, profile);
        // One byte stays free for the CR. Entries that do not fit are left out; the ESP32
        // keeps its own pending status (-4004) for them, as with the stock 300-byte buffer.
        if written.is_err() || writer.room() == 0 {
            writer.rewind(mark);
            break;
        }
        index = index.saturating_add(1);
    }
    Ok(())
}

fn write_get_one(
    writer: &mut Writer<'_>,
    siid: u16,
    piid: u16,
    view: &View,
    profile: &Profile,
) -> Result<(), ()> {
    writer.sp()?;
    writer.u16(siid)?;
    writer.sp()?;
    writer.u16(piid)?;
    writer.sp()?;
    match lookup(siid, piid, view, profile) {
        Ok(spell) => {
            writer.i32(code::OK)?;
            writer.sp()?;
            write_value(writer, spell)
        }
        Err(status) => writer.i32(status),
    }
}

impl Device {
    fn queue_set(&mut self, n: u8, prop: &[SetProp; BATCH], text: (u16, u16, u8)) {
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
            prop: *prop,
            code: [code::UNKNOWN; BATCH],
            settled: false,
        };
        self.note_exchange();
    }
}

fn write_set(
    writer: &mut Writer<'_>,
    n: u8,
    prop: &[SetProp; BATCH],
    code: &[i32; BATCH],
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
