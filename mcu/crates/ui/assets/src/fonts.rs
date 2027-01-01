//! Font sizes and character sets per screen. Reuse these faces for symbols
//! that belong to an icon, including the mode labels and the restart arrow.
use crate::{
    Result, encode,
    image::{Image, gray4},
};
use freetype::{Face, Library, face::LoadFlag};
use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::Path;

pub struct Fonts {
    pub light: Face,
    pub extra_light: Face,
    pub regular: Face,
    pub medium: Face,
}

struct Glyph {
    left: i32,
    top: i32,
    advance: i32,
    ink: Image,
}

fn glyph(face: &Face, size: u32, ch: char) -> Result<Glyph> {
    face.set_pixel_sizes(0, size)?;
    if face.get_char_index(ch as usize).is_none() {
        return Err(format!("missing glyph {ch:?}").into());
    }
    // FreeType uses a 16.16 matrix and a 26.6 translation. Lower the
    // climate minus by 17/64 px to keep the middle of its three rows
    // at full intensity. Reset the translation for every other glyph.
    let mut matrix = freetype::Matrix {
        xx: 1 << 16,
        xy: 0,
        yx: 0,
        yy: 1 << 16,
    };
    let mut offset = freetype::Vector {
        x: 0,
        y: if (size, ch) == (20, '−') { -17 } else { 0 },
    };
    face.set_transform(&mut matrix, &mut offset);
    // At 11 px a stem split across two columns makes short labels hard
    // to read. Keep the lighter fit for other sizes and antialias both.
    let target = if size == 11 {
        LoadFlag::TARGET_NORMAL
    } else {
        LoadFlag::TARGET_LIGHT
    };
    face.load_char(
        ch as usize,
        LoadFlag::RENDER | LoadFlag::FORCE_AUTOHINT | target,
    )?;
    let slot = face.glyph();
    let bitmap = slot.bitmap();
    let ink = Image::from_fn(bitmap.width() as usize, bitmap.rows() as usize, |x, y| {
        bitmap.buffer()[y * bitmap.pitch() as usize + x]
    });
    Ok(Glyph {
        left: slot.bitmap_left(),
        top: slot.bitmap_top(),
        advance: (slot.advance().x >> 6) as i32,
        ink,
    })
}

impl Fonts {
    pub fn load(directory: &Path) -> Result<Self> {
        let library = Library::init()?;
        let read = |weight: &str| {
            let path = directory.join(format!("Inter-{weight}.otf"));
            library
                .new_face(&path, 0)
                .map_err(|e| format!("{}: {e}", path.display()))
        };
        Ok(Self {
            light: read("Light")?,
            extra_light: read("ExtraLight")?,
            regular: read("Regular")?,
            medium: read("Medium")?,
        })
    }

    pub fn write(&self, out: &mut String) -> Result<()> {
        const DIGITS: &str = "0123456789";
        const TITLES: &[&str] = &[
            // The same 14 px face is used for device names and source-page labels.
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            " .,-_:/+()?…ĂÂÎȘȚăâîșț",
            "Power on",
            "Power off",
            "Sound on",
            "Sound off",
            "Matter code",
            "Pairing",
            "Network reset",
            "Unlock + pairing",
            "Unlock + reset",
            "Factory reset",
            "Reset filter",
            "Restart fan",
            "Child lock",
            "Unlock",
            "Resetting",
        ];
        const MODES: &[&str] = &[
            "Auto",
            "Sleep",
            "Level 1",
            "Level 2",
            "Level 3",
            "Favorite",
            "Child lock",
            "Unlocked",
        ];
        let light = ("Light", &self.light);
        let regular = ("Regular", &self.regular);
        let medium = ("Medium", &self.medium);
        for (name, (weight, face), px, strings) in [
            ("PM", light, 56, &[DIGITS][..]),
            ("PM_SMALL", light, 47, &[DIGITS]),
            (
                "LABEL",
                regular,
                11,
                &[DIGITS, "PM2.5:TVOC TempRH−", "Do not unplug"],
            ),
            ("SECOND", medium, 8, &["PM10", "COARSE", "TVOC"]),
            ("TIMER", medium, 10, &[DIGITS, ":"]),
            ("CLIMATE", light, 20, &[DIGITS, "−"]),
            ("UNIT", regular, 10, &[DIGITS, "°CF%:µg/m³pbs"]),
            ("NAME", regular, 15, MODES),
            ("TITLE", regular, 14, TITLES),
            ("PERCENT", light, 32, &[DIGITS]),
            ("PERCENT_100", light, 23, &[DIGITS]),
            ("PERCENT_SIGN", regular, 13, &["%"]),
            ("CODE", medium, 14, &[DIGITS]),
            ("CODE_TIME", regular, 9, &[DIGITS, ":"]),
            ("CODE_BIG", light, 28, &[DIGITS]),
            ("CODE_21", light, 22, &[DIGITS]),
            ("UPDATE", light, 16, &[DIGITS, "%−."]),
        ] {
            writeln!(
                out,
                "/// Inter {weight} {px} px.\npub static {name}: Font = Font {{ glyphs: &["
            )
            .unwrap();
            let characters: BTreeSet<_> = strings.iter().flat_map(|s| s.chars()).collect();
            let mut pixels = Vec::new();
            for ch in characters {
                let mut g = glyph(face, px, ch)?;
                g.ink.map(gray4);
                let (x, y, ink) = g.ink.crop();
                // Every font has its own byte stream. Pad each glyph to a
                // byte so random access needs only a checked 16-bit offset.
                let offset = u16::try_from(pixels.len())?;
                let code = u16::try_from(u32::from(ch))?;
                writeln!(
                    out,
                    "    Glyph {{ code: 0x{code:04X}, bearings: Bearings::new({}, {}), w: {}, h: {}, adv: {}, offset: {offset} }}, // {ch:?}",
                    g.left + x as i32,
                    ink.height as i32 - (g.top - y as i32),
                    ink.width,
                    ink.height,
                    g.advance
                )
                .unwrap();
                pixels.extend(encode::encode(&ink.data));
            }
            out.push_str("], pixels: ");
            encode::write_pixels(out, &pixels);
            out.push_str(" };\n");
        }
        Ok(())
    }
}

pub fn symbol(face: &Face, px: u32, ch: char) -> Result<Image> {
    Ok(glyph(face, px, ch)?.ink)
}

pub fn uv(face: &Face, px: u32, x: f64, baseline: i32, image: &mut Image, level: u8) -> Result<()> {
    let letters = [glyph(face, px, 'U')?, glyph(face, px, 'V')?];
    let advance: i32 = letters.iter().map(|g| g.advance).sum();
    let mut pen = (x - f64::from(advance) / 2.).round_ties_even() as i32;
    for g in letters {
        image.overlay(pen + g.left, baseline - g.top, &g.ink, level);
        pen += g.advance;
    }
    Ok(())
}
