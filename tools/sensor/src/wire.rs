//! MIIO LAN envelope compatible with the companion's `main/miio_wire.c`.
//! These algorithms are required by the existing transport. UART authorization
//! is a separate decision and cannot be inferred from a valid datagram.

use crate::Result;
use aes::{
    Aes128,
    cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::Pkcs7},
};
use md5::{Digest, Md5};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

pub type Token = Zeroizing<[u8; 16]>;
pub const MAX_PACKET: usize = 2080;
pub const HELLO: [u8; 32] = {
    let mut packet = [0xff; 32];
    packet[0] = 0x21;
    packet[1] = 0x31;
    packet[2] = 0;
    packet[3] = 32;
    packet
};

pub fn hello(packet: &[u8]) -> Result<(u64, u32)> {
    if packet.len() != 32 || packet[..4] != HELLO[..4] {
        return Err("invalid discovery reply".into());
    }
    Ok((
        u64::from_be_bytes(packet[4..12].try_into().unwrap()),
        u32::from_be_bytes(packet[12..16].try_into().unwrap()),
    ))
}

fn material(token: &Token) -> (Token, Token) {
    let key = Token::new(Md5::digest(token.as_slice()).into());
    let iv = Md5::new()
        .chain_update(key.as_slice())
        .chain_update(token.as_slice())
        .finalize();
    (key, Token::new(iv.into()))
}

fn checksum(token: &Token, packet: &[u8]) -> [u8; 16] {
    Md5::new()
        .chain_update(&packet[..16])
        .chain_update(token.as_slice())
        .chain_update(&packet[32..])
        .finalize()
        .into()
}

pub fn encode(token: &Token, did: u64, stamp: u32, text: &[u8]) -> Result<Vec<u8>> {
    if !(1..=2047).contains(&text.len()) {
        return Err("MIIO JSON length out of range".into());
    }
    let (key, iv) = material(token);
    let bytes = cbc::Encryptor::<Aes128>::new((&*key).into(), (&*iv).into())
        .encrypt_padded_vec_mut::<Pkcs7>(text);
    let mut packet = HELLO.to_vec();
    packet[2..4].copy_from_slice(&((32 + bytes.len()) as u16).to_be_bytes());
    packet[4..12].copy_from_slice(&did.to_be_bytes());
    packet[12..16].copy_from_slice(&stamp.to_be_bytes());
    packet.extend_from_slice(&bytes);
    let mic = checksum(token, &packet);
    packet[16..32].copy_from_slice(&mic);
    Ok(packet)
}

pub fn decode(token: &Token, did: u64, now: u32, packet: &[u8]) -> Result<Vec<u8>> {
    if !(48..=MAX_PACKET).contains(&packet.len())
        || !packet.len().is_multiple_of(16)
        || packet[..2] != HELLO[..2]
        || packet[2..4] != (packet.len() as u16).to_be_bytes()
        || packet[4..12] != did.to_be_bytes()
        || !bool::from(checksum(token, packet).ct_eq(&packet[16..32]))
    {
        return Err("invalid MIIO envelope".into());
    }
    let stamp = u32::from_be_bytes(packet[12..16].try_into().unwrap());
    // The device clock is a wrapping seconds counter, not Unix time.
    if (stamp.wrapping_sub(now) as i32).unsigned_abs() > 30 {
        return Err("stale MIIO reply".into());
    }
    let (key, iv) = material(token);
    let mut plain = cbc::Decryptor::<Aes128>::new((&*key).into(), (&*iv).into())
        .decrypt_padded_vec_mut::<Pkcs7>(&packet[32..])
        .map_err(|_| "invalid MIIO envelope")?;
    if plain.last() == Some(&0) {
        plain.pop();
    }
    Ok(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn response_must_match_device_time_and_authentication() {
        let token = Token::default();
        let mut bytes = encode(&token, 1 << 40, u32::MAX, b"{}").unwrap();
        assert_eq!(decode(&token, 1 << 40, 0, &bytes).unwrap(), b"{}");
        assert!(decode(&token, 1 << 40, 30, &bytes).is_err());
        assert!(decode(&token, 0, 0, &bytes).is_err());
        bytes[33] ^= 1;
        assert!(decode(&token, 1 << 40, 0, &bytes).is_err());
        for len in 0..bytes.len() {
            assert!(decode(&token, 1 << 40, 0, &bytes[..len]).is_err());
        }
    }
}

#[test]
fn matches_companion_wire_codec() {
    // Digest of a synthetic packet returned by miio_encode in the companion's
    // main/miio_wire.c at f5c303e, compiled with MIOT_HOST_TEST and OpenSSL.
    let json = br#"{"id":7,"method":"get_properties","params":[{"siid":91,"piid":42}]}"#;
    let packet = encode(&Token::default(), 0x1234_5678_aabb_ccdd, 42, json).unwrap();
    assert_eq!(
        hex::encode(Md5::digest(packet)),
        "b13796debe6a61fde127fb4ed279e32c"
    );
}
