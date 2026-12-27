//! Encode the smaller of the two formats understood by purifier-ui.
//! Runs can cross rows. Packed pixels always start a row on a byte boundary.
use crate::image::{Image, gray4};
use std::fmt::Write;

fn runs(pixels: &[u8]) -> Vec<u8> {
    let mut result = Vec::new();
    let mut remaining = pixels;
    while let Some(&v) = remaining.first() {
        let n = remaining.iter().take(16).take_while(|&&p| p == v).count();
        result.push((v << 4) | (n - 1) as u8);
        remaining = &remaining[n..];
    }
    result
}

fn packed(image: &Image) -> Vec<u8> {
    let mut result = Vec::new();
    for row in image.data.chunks(image.width.max(1)) {
        for pair in row.chunks(2) {
            result.push((pair[0] << 4) | pair.get(1).copied().unwrap_or(0));
        }
    }
    result
}

pub fn pixels(out: &mut String, image: &Image) {
    let runs = runs(&image.data);
    let packed = packed(image);
    let (kind, bytes) = if runs.len() < packed.len() {
        ("Runs", runs)
    } else {
        ("Packed", packed)
    };
    write!(out, "Pixels::{kind}(&[").unwrap();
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
    pixels(out, &image);
    out.push_str(" };\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn run_lengths_use_four_bits() {
        assert_eq!(runs(&[12; 17]), [0xcf, 0xc0]);
    }

    #[test]
    fn odd_rows_pad_independently() {
        let image = Image::from_fn(3, 2, |x, y| (3 * y + x + 1) as u8);
        assert_eq!(packed(&image), [0x12, 0x30, 0x45, 0x60]);
    }

    #[test]
    fn spaces_use_the_empty_packed_slice() {
        let mut rendered = String::new();
        pixels(&mut rendered, &Image::canvas().crop().2);
        assert_eq!(rendered, "Pixels::Packed(&[])");
    }
}
