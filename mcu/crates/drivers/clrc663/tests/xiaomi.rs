//! Host tests of the filter tag password: SHA-1 against FIPS 180 examples and a reference
//! implementation, and the password of an example UID.
use drv_clrc663::xiaomi::{password, sha1_short};
use proptest::prelude::*;

fn hex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

#[test]
fn sha1_matches_the_standard_examples() {
    assert_eq!(
        sha1_short(b"").unwrap().to_vec(),
        hex("da39a3ee5e6b4b0d3255bfef95601890afd80709")
    );
    assert_eq!(
        sha1_short(b"abc").unwrap().to_vec(),
        hex("a9993e364706816aba3e25717850c26c9cd0d89d")
    );
    // 55 bytes is the longest one-block message; 56 needs a second block.
    assert!(sha1_short(&[0x61; 55]).is_some());
    assert_eq!(sha1_short(&[0x61; 56]), None);
}

#[test]
fn an_example_uid_gives_its_password() {
    // Example UID, computed with an independent SHA-1.
    assert_eq!(
        password(&[0x04, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66]),
        [0xEC, 0x98, 0x05, 0xC8]
    );
}

/// Straightforward reference SHA-1 for the property test.
fn reference(msg: &[u8]) -> [u8; 20] {
    let mut m = msg.to_vec();
    let bits = (msg.len() as u64) * 8;
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&bits.to_be_bytes());
    let mut h = [
        0x6745_2301u32,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    for chunk in m.chunks(64) {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap());
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5A82_7999),
                20..40 => (b ^ c ^ d, 0x6ED9_EBA1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            (e, d, c, b, a) = (d, c, b.rotate_left(30), a, t);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, x) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&x.to_be_bytes());
    }
    out
}

proptest! {
    #[test]
    fn sha1_agrees_with_the_reference(msg in proptest::collection::vec(any::<u8>(), 0..=55)) {
        prop_assert_eq!(sha1_short(&msg), Some(reference(&msg)));
    }
}
