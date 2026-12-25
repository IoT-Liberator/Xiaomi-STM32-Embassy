//! Finding the one tag in the field, as ISO/IEC 14443-3 has it: request, anticollision and
//! select. A scan begins here; [`crate::ntag`] then talks to the tag.

use crate::{Error, Reader};
use embedded_hal_async::i2c::I2c;

/// ISO/IEC 14443-3 CRC_A, low byte first.
#[must_use]
pub fn crc_a(data: &[u8]) -> [u8; 2] {
    let mut crc: u16 = 0x6363;
    for &b in data {
        let low = crc.to_le_bytes()[0];
        let mut ch = b ^ low;
        ch ^= ch << 4;
        crc = (crc >> 8) ^ (u16::from(ch) << 8) ^ (u16::from(ch) << 3) ^ (u16::from(ch) >> 4);
    }
    crc.to_le_bytes()
}

/// A selected tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag {
    /// Answer to request.
    pub atqa: [u8; 2],
    /// Select acknowledge of the last cascade level.
    pub sak: u8,
    /// UID, `len` bytes valid.
    pub uid: [u8; 10],
    /// UID length: 4, 7 or 10.
    pub len: u8,
}

impl Tag {
    /// The valid UID bytes.
    #[must_use]
    pub fn uid(&self) -> &[u8] {
        self.uid.get(..usize::from(self.len)).unwrap_or(&[])
    }
}

/// Check one anticollision answer (four bytes and their XOR).
#[must_use]
pub fn bcc_ok(part: &[u8; 5]) -> bool {
    part[0] ^ part[1] ^ part[2] ^ part[3] == part[4]
}

/// SELECT frame for a cascade level: `sel 70 uid4 bcc crc`.
#[must_use]
pub fn select_frame(sel: u8, part: &[u8; 5]) -> [u8; 9] {
    let mut frame = [sel, 0x70, part[0], part[1], part[2], part[3], part[4], 0, 0];
    let crc = crc_a(frame.get(..7).unwrap_or(&[]));
    frame[7] = crc[0];
    frame[8] = crc[1];
    frame
}

/// REQA, then the anticollision and select cascade (one tag in the field).
///
/// # Errors
/// [`Error::Timeout`] when no tag answers; [`Error::Frame`] on a bad answer.
pub async fn select<B: I2c, R: Reader<B>>(
    reader: &mut R,
    bus: &mut B,
) -> Result<Tag, Error<B::Error>> {
    let mut atqa = [0u8; 2];
    if reader.exchange(bus, &[0x26], 7, &mut atqa).await? != 2 {
        return Err(Error::Frame);
    }
    let mut tag = Tag {
        atqa,
        sak: 0,
        uid: [0; 10],
        len: 0,
    };
    let mut len = 0usize;
    for sel in [0x93u8, 0x95, 0x97] {
        let mut part = [0u8; 5];
        if reader.exchange(bus, &[sel, 0x20], 0, &mut part).await? != 5 || !bcc_ok(&part) {
            return Err(Error::Frame);
        }
        let mut ans = [0u8; 3];
        if reader
            .exchange(bus, &select_frame(sel, &part), 0, &mut ans)
            .await?
            != 3
            || crc_a(&ans[..1]) != [ans[1], ans[2]]
        {
            return Err(Error::Frame);
        }
        tag.sak = ans[0];
        let cascade = tag.sak & 0x04 != 0;
        let bytes = if cascade { &part[1..4] } else { &part[..4] };
        for &b in bytes {
            let slot = tag.uid.get_mut(len).ok_or(Error::Frame)?;
            *slot = b;
            len = len.checked_add(1).ok_or(Error::Frame)?;
        }
        if !cascade {
            tag.len = u8::try_from(len).map_err(|_| Error::Frame)?;
            return Ok(tag);
        }
    }
    Err(Error::Frame)
}
