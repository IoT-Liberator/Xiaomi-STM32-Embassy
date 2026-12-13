//! Minimal grayscale PNG for the goldens: 8-bit gray, one IDAT of stored (uncompressed)
//! deflate blocks. The reader accepts only that form, which is what the writer produces; any
//! other PNG is rejected rather than misread.

const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// Encode `pixels` (row-major, 0–255) as a gray PNG.
pub fn encode(w: u32, h: u32, pixels: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    for row in pixels.chunks(w as usize) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = u16::try_from(block.len()).unwrap();
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);
    let mut out = SIG.to_vec();
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

/// Decode a PNG written by [`encode`]: `(width, height, pixels)`.
pub fn decode(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.get(..8)? != SIG {
        return None;
    }
    let mut pos = 8;
    let (mut w, mut h, mut z) = (0, 0, Vec::new());
    while pos + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) as usize;
        let kind = bytes.get(pos + 4..pos + 8)?;
        let data = bytes.get(pos + 8..pos + 8 + len)?;
        match kind {
            b"IHDR" => {
                w = u32::from_be_bytes(data.get(0..4)?.try_into().ok()?);
                h = u32::from_be_bytes(data.get(4..8)?.try_into().ok()?);
                if data.get(8..13)? != [8, 0, 0, 0, 0] {
                    return None;
                }
            }
            b"IDAT" => z.extend_from_slice(data),
            _ => {}
        }
        pos += 12 + len;
    }
    // Stored blocks only.
    let mut raw = Vec::new();
    let mut p = 2;
    loop {
        let last = *z.get(p)? & 1;
        if *z.get(p)? & 0b110 != 0 {
            return None;
        }
        let len = u16::from_le_bytes(z.get(p + 1..p + 3)?.try_into().ok()?) as usize;
        raw.extend_from_slice(z.get(p + 5..p + 5 + len)?);
        p += 5 + len;
        if last == 1 {
            break;
        }
    }
    let stride = w as usize + 1;
    let mut pixels = Vec::new();
    for row in raw.chunks(stride) {
        if row.first() != Some(&0) || row.len() != stride {
            return None;
        }
        pixels.extend_from_slice(row.get(1..)?);
    }
    (pixels.len() == (w * h) as usize).then_some((w, h, pixels))
}
