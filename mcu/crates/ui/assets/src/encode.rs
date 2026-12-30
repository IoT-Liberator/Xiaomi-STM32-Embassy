//! Lossless four-bit coverage for `purifier_ui::gfx::Pixels`. Isolated
//! antialiased pixels take one nibble. Blank and solid runs can span rows.
use crate::image::{Image, gray4};
use std::fmt::Write;

pub fn encode(mut pixels: &[u8]) -> Vec<u8> {
    let mut nibbles = Vec::new();
    while let Some(&v) = pixels.first() {
        let limit = if v == 0 { 15 } else { 19 };
        let n = pixels.iter().take(limit).take_while(|&&p| p == v).count();
        if v == 0 {
            nibbles.extend([0, (n - 1) as u8]);
        } else if n >= 4 {
            nibbles.extend([0, 15, v, (n - 4) as u8]);
        } else {
            nibbles.extend_from_slice(&pixels[..n]);
        }
        pixels = &pixels[n..];
    }
    nibbles
        .chunks(2)
        .map(|p| (p[0] << 4) | p.get(1).copied().unwrap_or(0))
        .collect()
}

pub fn write_pixels(out: &mut String, bytes: &[u8]) {
    out.push_str("Pixels(&[");
    for (i, byte) in bytes.iter().enumerate() {
        if i != 0 {
            out.push_str(", ");
        }
        write!(out, "0x{byte:02X}").unwrap();
    }
    out.push_str("])");
}

pub fn bitmap(out: &mut String, name: &str, mut image: Image) {
    image.map(gray4);
    let (x, y, image) = image.crop();
    write!(
        out,
        "{name}: Bitmap = Bitmap {{ x: {x}, y: {y}, w: {}, h: {}, pixels: ",
        image.width, image.height
    )
    .unwrap();
    write_pixels(out, &encode(&image.data));
    out.push_str(" };\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_literals_and_padding() {
        assert_eq!(encode(&[1, 2, 15]), [0x12, 0xf0]);
        assert_eq!(encode(&[3; 3]), [0x33, 0x30]);
    }

    #[test]
    fn runs_split_at_the_last_representable_length() {
        assert_eq!(encode(&[0; 16]), [0x0e, 0x00]);
        assert_eq!(encode(&[7; 4]), [0x0f, 0x70]);
        assert_eq!(encode(&[15; 20]), [0x0f, 0xff, 0xf0]);
    }

    #[test]
    fn spaces_need_no_payload() {
        let mut rendered = String::new();
        write_pixels(&mut rendered, &encode(&Image::canvas().crop().2.data));
        assert_eq!(rendered, "Pixels(&[])");
    }
}
