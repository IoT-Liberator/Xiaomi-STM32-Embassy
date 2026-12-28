//! A property value together with the way it is written on the line. The lookups of the models and
//! of service 91 return one, the replies and the reports write it.

use crate::text::Writer;
use crate::{CURVE_FIELDS, LastStop};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WireValue {
    Bool(bool),
    Num(u16),
    Deci(i16),
    Int(i32),
    Big(u32),
    /// A fixed quoted word.
    Word(&'static str),
    /// `"35,75,115,150,250"`.
    Bands([u16; 5]),
    /// `"%x:%x:%x:%x:%x:%x:%x"` of the UID, last byte first (as v17 sends it).
    Uid([u8; 7]),
    /// `"%02X:…"` of the UID, first byte first.
    UidText([u8; 7]),
    /// `"%x:%x:%x:%x"` of one tag page.
    Page([u8; 4]),
    /// A decimal number in quotes.
    Quoted(u16),
    /// `"%s%s"` of the two cola fields.
    Cola([u8; 32]),
    /// 91:30.
    Csv([Option<i32>; CURVE_FIELDS]),
    /// 91:7, `"<cause>,<step>,<stop>"`, `-` for what is not kept.
    LastStop(LastStop),
    /// 91:4, `"<len>,<crc32>"`.
    Image(u32, u32),
    /// 91:5, `"<major>.<minor>.<patch>+<build>"`.
    Version(u16, u16, u16, u32),
    /// 91:6 (12 bytes) and 91:13 (five words), as quoted lower-case hex with leading zeros.
    Hex([u8; 12], u8),
    /// 91:14, `"H"` and the header byte in hex.
    Kind(u8),
}

/// A counter as MIIO carries it: the stock grammar's integers stop at `i32::MAX`, so a larger
/// value (an erased EEPROM cell reads `0xFFFF_FFFF`) is no value at all.
pub(crate) fn big(value: u32) -> Option<WireValue> {
    (value <= i32::MAX.unsigned_abs()).then_some(WireValue::Big(value))
}

pub(crate) fn write_value(writer: &mut Writer<'_>, spell: WireValue) -> Result<(), ()> {
    match spell {
        WireValue::Bool(true) => writer.str("true"),
        WireValue::Bool(false) => writer.str("false"),
        WireValue::Num(value) => writer.u16(value),
        WireValue::Deci(value) => writer.deci(value),
        WireValue::Int(value) => writer.i32(value),
        WireValue::Big(value) => writer.u32(value),
        WireValue::Word(word) => {
            writer.byte(b'"')?;
            writer.str(word)?;
            writer.byte(b'"')
        }
        WireValue::Image(len, crc) => {
            writer.byte(b'"')?;
            writer.u32(len)?;
            writer.byte(b',')?;
            hex_fixed(writer, &crc.to_be_bytes())?;
            writer.byte(b'"')
        }
        WireValue::Version(major, minor, patch, build) => {
            writer.byte(b'"')?;
            writer.u16(major)?;
            writer.byte(b'.')?;
            writer.u16(minor)?;
            writer.byte(b'.')?;
            writer.u16(patch)?;
            writer.byte(b'+')?;
            hex_fixed(writer, &build.to_be_bytes())?;
            writer.byte(b'"')
        }
        WireValue::Bands(bands) => {
            writer.byte(b'"')?;
            for (index, value) in bands.into_iter().enumerate() {
                if index > 0 {
                    writer.byte(b',')?;
                }
                writer.u16(value)?;
            }
            writer.byte(b'"')
        }
        WireValue::Uid(uid) => hex_list(writer, uid.iter().rev().copied()),
        WireValue::UidText(uid) => {
            writer.byte(b'"')?;
            for (index, byte) in uid.into_iter().enumerate() {
                if index > 0 {
                    writer.byte(b':')?;
                }
                for digit in [byte >> 4, byte & 15] {
                    writer.byte(*b"0123456789ABCDEF".get(usize::from(digit)).ok_or(())?)?;
                }
            }
            writer.byte(b'"')
        }
        WireValue::Page(page) => hex_list(writer, page.into_iter()),
        WireValue::Quoted(value) => {
            writer.byte(b'"')?;
            writer.u16(value)?;
            writer.byte(b'"')
        }
        WireValue::Csv(fields) => write_csv(writer, &fields),
        WireValue::LastStop(last) => {
            writer.byte(b'"')?;
            writer.u16(last.cause.into())?;
            match last.note {
                Some((step, reason)) => {
                    writer.byte(b',')?;
                    writer.u16(step.into())?;
                    writer.byte(b',')?;
                    writer.u16(reason.into())?;
                }
                None => writer.str(",-,-")?,
            }
            writer.byte(b'"')
        }
        WireValue::Hex(bytes, len) => {
            writer.byte(b'"')?;
            hex_fixed(writer, bytes.get(..usize::from(len)).unwrap_or_default())?;
            writer.byte(b'"')
        }
        WireValue::Kind(header) => {
            writer.str("\"H")?;
            hex_fixed(writer, &[header])?;
            writer.byte(b'"')
        }
        WireValue::Cola(cola) => {
            writer.byte(b'"')?;
            let (first, second) = cola.split_at(16);
            for half in [first, second] {
                for &byte in half.iter().take_while(|&&b| b != 0) {
                    // Only printable text; anything else ends that half, as a NUL would.
                    if !(0x20..0x7f).contains(&byte) || byte == b'"' {
                        break;
                    }
                    writer.byte(byte)?;
                }
            }
            writer.byte(b'"')
        }
    }
}

/// `"a,b,-,c"`: the fields of 91:30, `-` for an absent one.
pub(crate) fn write_csv(writer: &mut Writer<'_>, fields: &[Option<i32>]) -> Result<(), ()> {
    writer.byte(b'"')?;
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            writer.byte(b',')?;
        }
        match field {
            Some(value) => writer.i32(*value)?,
            None => writer.byte(b'-')?,
        }
    }
    writer.byte(b'"')
}

/// Two lower-case hex digits per byte.
pub(crate) fn hex_fixed(writer: &mut Writer<'_>, bytes: &[u8]) -> Result<(), ()> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for &byte in bytes {
        writer.byte(*DIGITS.get(usize::from(byte >> 4)).ok_or(())?)?;
        writer.byte(*DIGITS.get(usize::from(byte & 0x0F)).ok_or(())?)?;
    }
    Ok(())
}

/// `"a:b:c"` in lower-case hex without leading zeros, as `%x`.
fn hex_list(writer: &mut Writer<'_>, bytes: impl Iterator<Item = u8>) -> Result<(), ()> {
    writer.byte(b'"')?;
    for (index, byte) in bytes.enumerate() {
        if index > 0 {
            writer.byte(b':')?;
        }
        writer.hex(byte)?;
    }
    writer.byte(b'"')
}
