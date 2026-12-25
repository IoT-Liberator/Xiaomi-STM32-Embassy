//! The properties in the lines `result` and `properties_changed`. [`crate::Device`] calls it when it
//! sends one of them.

use crate::profile::{Profile, Properties};
use crate::service91::service91_value;
use crate::text::Writer;
use crate::wire_value::{Spell, write_value};
use crate::{BATCH, EXT_SIID, SetProp, View, code, mb3, service91_listed};

pub(crate) fn write_get(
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

pub(crate) fn write_set(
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

pub(crate) fn write_report(
    writer: &mut Writer<'_>,
    view: &View,
    profile: &Profile,
) -> Result<bool, ()> {
    let mut any = false;
    let mut push = |(siid, piid), value: Option<Spell>| -> Result<(), ()> {
        if let Some(spell) = value {
            writer.sp()?;
            writer.u16(siid)?;
            writer.sp()?;
            writer.u16(piid)?;
            writer.sp()?;
            write_value(writer, spell)?;
            any = true;
        }
        Ok(())
    };
    match profile.properties {
        Properties::V17 => mb3::FIELDS
            .into_iter()
            .try_for_each(|id| push(id, mb3::lookup(id.0, id.1, view).ok()))?,
        Properties::Mapped(base, extra) => base
            .iter()
            .chain(extra)
            .try_for_each(|&(key, field)| push(key, profile.value(field, view)))?,
    }
    Ok(any)
}

/// Service 91 is shared. Only a v17 product can access the EEPROM-backed namespace.
fn lookup(siid: u16, piid: u16, view: &View, profile: &Profile) -> Result<Spell, i32> {
    if siid == EXT_SIID && service91_listed(piid) {
        return service91_value(siid, piid, &view.service91).ok_or(code::FAILED);
    }
    match profile.properties {
        Properties::V17 => mb3::lookup(siid, piid, view),
        Properties::Mapped(..) => profile.read((siid, piid), view),
    }
}
