//! Compose the panel icons at their intended screen positions. Rust draws
//! badges and diagonal marks from coverage to keep their edges consistent.
use crate::{
    Result, encode, filter,
    fonts::{self, Fonts},
    image::{HEIGHT, Image, WIDTH, scale},
};
use std::fmt::Write;

const DIM: u8 = 120;

fn artwork(name: &str, level: u8) -> Result<Image> {
    Image::artwork(&format!("icons/{name}"), level)
}

/// Count the centers inside a 16 × 16 grid of subpixels.
fn covered(x: usize, y: usize, inside: impl Fn(f64, f64) -> bool) -> u32 {
    let mut count = 0;
    for row in 0..16 {
        for col in 0..16 {
            count += u32::from(inside(
                x as f64 + (col as f64 + 0.5) / 16.,
                y as f64 + (row as f64 + 0.5) / 16.,
            ));
        }
    }
    count
}

fn coverage(inside: impl Fn(f64, f64) -> bool) -> Image {
    Image::from_fn(WIDTH, HEIGHT, |x, y| {
        (f64::from(covered(x, y, &inside)) * 255. / 256.).round_ties_even() as u8
    })
}

fn bar(cx: f64, cy: f64, radius: f64, width: f64, sign: f64) -> Image {
    coverage(|x, y| {
        let (dx, dy) = (x - cx, sign * (y - cy));
        (dx + dy).abs() < width / 2. && (dx - dy).abs() < 2. * radius
    })
}

fn slash(image: &mut Image, x: f64, y: f64, radius: f64) {
    let gap = bar(x, y, radius + 1.5, 10., 1.);
    for (p, g) in image.data.iter_mut().zip(gap.data) {
        *p = scale(*p, 255 - g);
    }
    image.overlay(0, 0, &bar(x, y, radius, 4., 1.), 255);
}

fn center(image: &mut Image, ink: &Image, x: i32, y: i32, level: u8) {
    image.overlay(
        x - (ink.width / 2) as i32,
        y - (ink.height / 2) as i32,
        ink,
        level,
    );
}

fn moon(d: usize, width: f64) -> Image {
    let size = d as f64;
    let r = size / 2.;
    Image::from_fn(d, d, |x, y| {
        let count = covered(x, y, |x, y| {
            let outer = (x - r).hypot(y - r);
            let inner = (x - size * 0.86).hypot(y - size * 0.22);
            let shape = |w| outer < r - w && inner > r * 0.88 + w;
            shape(0.) && !shape(width)
        });
        (count * 255 / 256) as u8
    })
}

#[derive(Clone, Copy)]
enum Mode {
    Auto,
    Sleep,
    Level(i32),
    Favorite,
}

fn mode_icon(f: &Fonts, mode: Mode, big: bool) -> Result<Image> {
    let mut im = if big {
        Image::canvas()
    } else {
        artwork("mode", 255)?
    };

    let (x, y, step) = if big { (64, 37, 14) } else { (116, 85, 4) };
    match mode {
        Mode::Auto => {
            let auto = if big {
                fonts::symbol(&f.light, 50, 'A')?
            } else {
                fonts::symbol(&f.regular, 15, 'A')?
            };
            center(&mut im, &auto, x, y, 255);
        }
        Mode::Sleep => {
            let sleep = if big { moon(42, 2.6) } else { moon(12, 1.25) };
            center(&mut im, &sleep, x, y, 255);
        }
        Mode::Level(count) => {
            let wave = if big {
                fonts::symbol(&f.extra_light, 80, '~')?
            } else {
                fonts::symbol(&f.regular, 19, '~')?
            };
            for row in 0..count {
                center(&mut im, &wave, x, y + step * (2 * row - count + 1) / 2, 255);
            }
        }
        Mode::Favorite => {
            let heart = if big {
                fonts::symbol(&f.extra_light, 57, '♡')?
            } else {
                fonts::symbol(&f.regular, 15, '♡')?
            };
            center(&mut im, &heart, x, y + if big { 2 } else { 1 }, 255);
        }
    }
    Ok(im)
}

fn speaker(cx: f64, cy: f64, k: f64, waves: Option<&str>) -> Result<Image> {
    let a = (7. * k).round_ties_even();
    let b = (4. * k).round_ties_even();
    let back = (6. * k).round_ties_even();
    let mut image = coverage(|x, y| {
        let dy = (y - cy).abs();
        (x > cx - a - back && x < cx - a + 0.01 && dy < b)
            || (x >= cx - a && x < cx && dy < b + (x - cx + a))
    });
    if let Some(name) = waves {
        image.overlay(0, 0, &artwork(name, 255)?, 255);
    } else {
        slash(&mut image, cx, cy, (13. * k).round_ties_even());
    }
    Ok(image)
}

fn triangle(grow: f64) -> Image {
    let offset = grow * 5f64.sqrt() / 2.;
    coverage(|x, y| y < 90. + grow && (x - 108.5).abs() < (y - 59.) / 2. + offset && y > 59. - grow)
}

fn badge(f: &Fonts, unknown: bool) -> Result<Image> {
    let mut image = triangle(0.);
    if unknown {
        let mark = fonts::symbol(&f.medium, 19, '?')?;
        let left = (108.5 - mark.width as f64 / 2.).round_ties_even() as usize;
        let top = 87 - mark.height;
        for (i, p) in mark.data.iter().enumerate() {
            let at = (top + i / mark.width) * WIDTH + left + i % mark.width;
            image.data[at] = scale(image.data[at], 255 - p);
        }
    } else {
        for y in (70..80).chain(82..85) {
            image.data[y * WIDTH + 107..y * WIDTH + 110].fill(0);
        }
    }
    Ok(image)
}

pub fn treatment(out: &mut String, f: &Fonts, guard: impl Fn(&str) -> String) -> Result<()> {
    for (name, x, y, r) in [
        ("ion", 60., 46., 19.),
        ("plasma", 64., 48., 32.),
        ("uv", 64., 48., 34.),
    ] {
        let guard = guard(name);
        for (state, level) in [("OFF", DIM), ("ON", 255)] {
            let mut image = artwork(&format!("{name}-big"), level)?;
            if name == "uv" {
                fonts::uv(&f.medium, 36, 64., 61, &mut image, level)?
            }
            if level == DIM {
                slash(&mut image, x, y, r)
            }
            out.push_str(&guard);
            encode::bitmap(
                out,
                &format!("static {}_{state}", name.to_uppercase()),
                image,
            );
        }
    }
    Ok(())
}

fn status_icons(add: &mut impl FnMut(&str, Image), f: &Fonts) -> Result<()> {
    for (name, mode) in [
        ("AUTO", Mode::Auto),
        ("SLEEP", Mode::Sleep),
        ("LEVEL_1", Mode::Level(1)),
        ("LEVEL_2", Mode::Level(2)),
        ("LEVEL_3", Mode::Level(3)),
        ("FAVORITE", Mode::Favorite),
    ] {
        add(&format!("MODE_{name}"), mode_icon(f, mode, false)?);
        add(&format!("MODE_BIG_{name}"), mode_icon(f, mode, true)?);
    }
    for (name, file) in [
        ("MODE_BIG_RING", "mode-big"),
        ("WIFI_0", "wifi-0"),
        ("WIFI_1", "wifi-1"),
        ("WIFI_2", "wifi-2"),
        ("WIFI_DOT", "wifi-dot"),
        ("LOCK", "lock"),
        ("UNLOCK", "unlock"),
        ("ION", "ion"),
        ("PLASMA", "plasma"),
    ] {
        add(name, artwork(file, 255)?);
    }
    let mut uv = artwork("uv", 255)?;
    fonts::uv(&f.medium, 9, 8.5, 12, &mut uv, 255)?;
    add("UV", uv);
    for (name, file) in [
        ("BAR", "bar"),
        ("LOCK_BIG", "lock-big"),
        ("LOCK_BIG_OPEN", "unlock-big"),
        ("LOCK_HOLD", "lock-hold"),
        ("UNLOCK_HOLD", "unlock-hold"),
    ] {
        add(name, artwork(file, 255)?);
    }
    Ok(())
}

fn feedback_icons(add: &mut impl FnMut(&str, Image), f: &Fonts) -> Result<()> {
    let sun = fonts::symbol(&f.regular, 62, '☀')?;
    for (name, level) in [("SUN", 255), ("SUN_OFF", 110)] {
        let mut page = Image::canvas();
        center(&mut page, &sun, 64, 34, level);
        if level != 255 {
            slash(&mut page, 64., 34., 24.);
        }
        add(name, page);
    }
    add("SUN_BAR", artwork("sun-bar", 255)?);
    add("SPEAKER", speaker(62., 46., 2.1, Some("speaker"))?);
    add("SPEAKER_OFF", speaker(62., 46., 2.1, None)?);
    add("SOUND_ON", speaker(60., 36., 1.2, Some("sound"))?);
    add("SOUND_OFF", speaker(63., 36., 1.2, None)?);
    add("POWER", artwork("power", 255)?);
    add("PAIRING", artwork("pairing", 255)?);
    let mut reset = artwork("pairing", DIM)?;
    slash(&mut reset, 60., 33., 17.);
    add("NETWORK_RESET", reset);
    for (name, x, y, px) in [("RESTART", 64, 36, 44), ("RESTART_SMALL", 107, 74, 22)] {
        let mut page = Image::canvas();
        center(&mut page, &fonts::symbol(&f.regular, px, '↻')?, x, y, 255);
        add(name, page);
    }
    let mut cancel = artwork("cancelled", 255)?;
    for sign in [1., -1.] {
        cancel.overlay(0, 0, &bar(64., 48., 19., 4., sign), 255);
    }
    add("CANCELLED", cancel);
    add("FILTER", filter::large());
    add("FILTER_SMALL", filter::small());
    add("FILTER_BAR", artwork("filter-bar", 255)?);
    let mut arrow = artwork("update-arrow", 255)?;
    arrow.overlay(
        0,
        0,
        &coverage(|x, y| y > 26. && (x - 64.).abs() < 38. - y),
        255,
    );
    add("UPDATE_ARROW", arrow);
    add("UPDATE_BAR", artwork("update-bar", 255)?);
    add("BADGE_EDGE", triangle(1.));
    add("BADGE_ALERT", badge(f, false)?);
    add("BADGE_UNKNOWN", badge(f, true)?);
    Ok(())
}

fn logos(add: &mut impl FnMut(&str, Image)) -> Result<()> {
    let mut logo = Image::load("matter-logo")?;
    logo.map(|v| 255 - v);
    for (name, x, y, n) in [
        ("WINDOW", 93, 85, 17),
        ("HOLD", 64, 36, 36),
        ("QR", 107, 15, 20),
        ("CODE", 20, 38, 26),
        ("CODE_21", 16, 38, 24),
        ("NO_SLOT", 52, 42, 62),
        ("IDENTIFY", 64, 47, 54),
    ] {
        let mut page = Image::canvas();
        center(&mut page, &logo.resize(n, n), x, y, 255);
        add(&format!("MATTER_{name}"), page);
    }
    add("IDENTIFY_RING", artwork("identify", 255)?);
    let mut boot = Image::load("boot-logo")?;
    if (boot.width, boot.height) != (WIDTH, HEIGHT) {
        return Err("boot-logo.png must be 128 × 96".into());
    }
    // Clear the space where the firmware rotates its ring during boot.
    for (i, v) in boot.data.iter_mut().enumerate() {
        if ((i % WIDTH) as f64 + 0.5 - 51.).hypot((i / WIDTH) as f64 + 0.5 - 34.) < 23.5 {
            *v = 0;
        }
    }
    add("BOOT_LOGO", boot);
    Ok(())
}

pub fn write(out: &mut String, f: &Fonts) -> Result<()> {
    let mut add =
        |name: &str, image: Image| encode::bitmap(out, &format!("pub static {name}"), image);
    status_icons(&mut add, f)?;
    feedback_icons(&mut add, f)?;
    logos(&mut add)?;

    writeln!(
        out,
        "/// First quarter of a sine, 128 steps, scaled to 16384."
    )
    .unwrap();
    let sine: Vec<_> = (0..=128)
        .map(|i| {
            (16384. * (std::f64::consts::FRAC_PI_2 * f64::from(i) / 128.).sin()).round_ties_even()
                as i16
        })
        .collect();
    writeln!(out, "pub static SINE: [i16; 129] = {sine:?};").unwrap();
    Ok(())
}
