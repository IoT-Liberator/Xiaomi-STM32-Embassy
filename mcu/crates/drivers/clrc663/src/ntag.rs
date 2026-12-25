//! NTAG/Ultralight commands: read and write pages, and log in with the password. For a tag that
//! [`crate::select`] has found.

use crate::chip::MIN_FRAME_ERR;
use crate::{Error, Reader, crc_a};
use embedded_hal_async::i2c::I2c;

/// READ: four pages (16 bytes) from `page`.
///
/// # Errors
/// [`Error::Frame`] on a NAK (a protected page before authentication) or a bad CRC.
pub async fn read<B: I2c, R: Reader<B>>(
    reader: &mut R,
    bus: &mut B,
    page: u8,
) -> Result<[u8; 16], Error<B::Error>> {
    let crc = crc_a(&[0x30, page]);
    let mut ans = [0u8; 18];
    if reader
        .exchange(bus, &[0x30, page, crc[0], crc[1]], 0, &mut ans)
        .await
        .map_err(nak)?
        != 18
    {
        return Err(Error::Frame);
    }
    let (data, tail) = ans.split_first_chunk::<16>().ok_or(Error::Frame)?;
    if crc_a(data) != tail {
        return Err(Error::Frame);
    }
    Ok(*data)
}

/// A 4-bit NAK arrives as MinFrameErr; report it as [`Error::Frame`] like other refusals.
fn nak<E>(e: Error<E>) -> Error<E> {
    match e {
        Error::Rx(MIN_FRAME_ERR) => Error::Frame,
        other => other,
    }
}

/// The 4-bit ACK of WRITE; anything else is a NAK.
pub const ACK: u8 = 0x0A;

/// WRITE: one page (4 bytes) at `page`. Pages from 4 on need [`pwd_auth`] first on a
/// protected tag. The caller should read the page back: the ACK says the tag took it.
///
/// # Errors
/// [`Error::Frame`] on a NAK or an answer that is not the 4-bit ACK.
pub async fn write<B: I2c, R: Reader<B>>(
    reader: &mut R,
    bus: &mut B,
    page: u8,
    data: [u8; 4],
) -> Result<(), Error<B::Error>> {
    let [d0, d1, d2, d3] = data;
    let crc = crc_a(&[0xA2, page, d0, d1, d2, d3]);
    let nibble = reader
        .write_reply(bus, &[0xA2, page, d0, d1, d2, d3, crc[0], crc[1]])
        .await?;
    if nibble & 0x0F == ACK {
        Ok(())
    } else {
        Err(Error::Frame)
    }
}

/// PWD_AUTH with a 32-bit password; returns the tag's PACK.
///
/// # Errors
/// [`Error::Frame`] on a NAK (wrong password) or a bad CRC.
pub async fn pwd_auth<B: I2c, R: Reader<B>>(
    reader: &mut R,
    bus: &mut B,
    pwd: [u8; 4],
) -> Result<[u8; 2], Error<B::Error>> {
    let mut frame = [0x1B, pwd[0], pwd[1], pwd[2], pwd[3], 0, 0];
    let crc = crc_a(frame.get(..5).unwrap_or(&[]));
    frame[5] = crc[0];
    frame[6] = crc[1];
    let mut ans = [0u8; 4];
    if reader
        .exchange(bus, &frame, 0, &mut ans)
        .await
        .map_err(nak)?
        != 4
        || crc_a(&ans[..2]) != [ans[2], ans[3]]
    {
        return Err(Error::Frame);
    }
    Ok([ans[0], ans[1]])
}
