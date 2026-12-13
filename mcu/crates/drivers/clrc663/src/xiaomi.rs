//! Password of the Xiaomi purifier filter tag, as v17 derives it from the seven-byte UID
//! (`0x0801C054`): the SHA-1 of the UID, and four of its bytes picked from an offset its first
//! byte gives. The scheme is publicly documented; the owner decided to keep it in the
//! repository (2026-12-04).

/// SHA-1 of a message of at most 55 bytes (one block); `None` if it is longer.
#[must_use]
pub fn sha1_short(msg: &[u8]) -> Option<[u8; 20]> {
    let mut block = [0u8; 64];
    block.get_mut(..msg.len())?.copy_from_slice(msg);
    *block.get_mut(msg.len())? = 0x80;
    if msg.len() > 55 {
        return None;
    }
    let bits = u64::try_from(msg.len()).ok()?.checked_mul(8)?;
    block.get_mut(56..)?.copy_from_slice(&bits.to_be_bytes());

    let mut w = [0u32; 16];
    for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];
    let [mut a, mut b, mut c, mut d, mut e] = h;
    for round in 0..80u8 {
        // The schedule as a sliding window of the last 16 words: w[0] is word `round`.
        if round >= 16 {
            let [w0, _, w2, _, _, _, _, _, w8, _, _, _, _, w13, _, _] = w;
            w.rotate_left(1);
            if let Some(last) = w.last_mut() {
                *last = (w13 ^ w8 ^ w2 ^ w0).rotate_left(1);
            }
        }
        let wi = if round >= 16 {
            w.last().copied().unwrap_or(0)
        } else {
            w.get(usize::from(round)).copied().unwrap_or(0)
        };
        let (f, k) = match round {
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
            .wrapping_add(wi);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = t;
    }
    for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
        *x = x.wrapping_add(y);
    }
    let mut out = [0u8; 20];
    for (o, x) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *o = x.to_be_bytes();
    }
    Some(out)
}

/// The tag password for `uid`.
#[must_use]
pub fn password(uid: &[u8; 7]) -> [u8; 4] {
    let h = sha1_short(uid).unwrap_or([0; 20]);
    let start = usize::from(h.first().copied().unwrap_or(0));
    let at = |offset: usize| {
        h.iter()
            .cycle()
            .nth(start.wrapping_add(offset) % 20)
            .copied()
            .unwrap_or(0)
    };
    [at(0), at(5), at(13), at(17)]
}
