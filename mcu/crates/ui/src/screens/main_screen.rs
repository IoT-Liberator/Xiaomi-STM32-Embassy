//! The main screen: air quality in large digits, climate, network and mode. [`crate::Ui`] draws
//! it when nothing else asks for the panel.

use super::view::{BarKind, MainView, ModeView, NetIcon};
use super::{block, level};
use crate::assets as a;
use crate::fmt::{Buf, mm_ss};
use crate::gfx::{Bitmap, Style, bitmap, bitmap_moved, text, text_right};
use display_core::{Framebuffer, WHITE};

/// Main screen: PM2.5 in large digits with the bar beside it, then climate, Wi-Fi and mode.
pub fn main_screen(fb: &mut Framebuffer, v: &MainView) {
    with_sources(fb, v, false, None);
}

pub(crate) fn with_sources(
    fb: &mut Framebuffer,
    v: &MainView,
    bound: bool,
    caption: Option<(&crate::panel::sources::Name, u8)>,
) {
    fb.clear(0);
    text(fb, Style::new(&a::LABEL, level::LABEL), 4, 14, "PM2.5");
    // With simultaneous treatment and lock indicators keep the header
    // between the PM2.5 and secondary labels. Leave the local layout intact.
    let mut x = if bound { 38 } else { 44 };
    for (on, icon, advance) in [
        (v.functions.ionizer, &a::ION, 19),
        (v.functions.plasma, &a::PLASMA, 18),
        (v.functions.uv, &a::UV, 22),
        (v.lock, &a::LOCK, 14),
    ] {
        if on {
            bitmap_moved(fb, icon, x, 0, WHITE);
            x += if bound {
                i32::from(icon.w) + 1
            } else {
                advance
            };
        }
    }
    if bound {
        super::sources::mark(fb, x.clamp(55, 80));
    }
    match v.pm25 {
        Some(pm) if pm < 1000 => {
            let s = Buf::<4>::format(format_args!("{pm}"));
            let style = Style::new(&a::PM, WHITE).tracked(-1);
            text(fb, style, 2, 63, s.as_str());
        }
        Some(pm) => {
            let s = Buf::<4>::format(format_args!("{}", pm.min(9999)));
            let style = Style::new(&a::PM_SMALL, WHITE).tracked(-2);
            text(fb, style, 2, 61, s.as_str());
        }
        None => {
            block(fb, 6, 43, 17, 3, WHITE);
            block(fb, 30, 43, 17, 3, WHITE);
        }
    }
    if let Some(secs) = v.window {
        let style = Style::new(&a::TIMER, WHITE);
        text_right(fb, style, 127, 14, mm_ss(secs).as_str());
    } else if let Some(bar) = v.bar {
        let label = match bar.kind {
            BarKind::Pm25 => "",
            BarKind::Pm1 => "PM1",
            BarKind::Pm10 => "PM10",
            BarKind::Coarse => "COARSE",
            BarKind::Tvoc => "TVOC",
        };
        let style = Style::new(&a::SECOND, WHITE);
        let style = if bar.kind == BarKind::Coarse {
            style.tracked(-1)
        } else {
            style
        };
        text_right(fb, style, 126, 14, label);
    }
    if let Some(bar) = v.bar {
        for i in 0..4u8 {
            let gray = if i < bar.lit { WHITE } else { level::BAR_OFF };
            bitmap_moved(fb, &a::BAR, 0, -11 * i32::from(i), gray);
        }
    }
    block(fb, 0, 71, 128, 1, level::LINE);
    if let Some((name, gray)) = caption {
        super::sources::label(fb, name, 3, 90, 81, gray);
    } else {
        climate(fb, v);
    }
    if v.window.is_some() {
        bitmap(fb, &a::MATTER_WINDOW, WHITE);
    } else {
        wifi(fb, v.net);
    }
    bitmap(fb, small_symbol(v.mode), WHITE);
}

fn climate(fb: &mut Framebuffer, v: &MainView) {
    let value = |fb: &mut Framebuffer, x: i32, s: Option<&str>, unit: &str| {
        let end = if let Some(s) = s {
            text(fb, Style::new(&a::CLIMATE, WHITE).tracked(-1), x, 91, s)
        } else {
            block(fb, x + 2, 83, 7, 2, WHITE);
            block(fb, x + 12, 83, 7, 2, WHITE);
            x + 22
        };
        text(fb, Style::new(&a::UNIT, level::UNIT), end + 1, 91, unit)
    };
    let temp = v.temp.map(|t| {
        let sign = if t < 0 { "\u{2212}" } else { "" };
        Buf::<8>::format(format_args!("{sign}{}", t.unsigned_abs()))
    });
    let rh = v.rh.map(|rh| Buf::<4>::format(format_args!("{rh}")));
    let wide = temp
        .as_ref()
        .is_some_and(|t| t.as_str().chars().count() > 2);
    let unit = v.temp_unit.suffix();
    let end = value(fb, 2, temp.as_ref().map(Buf::as_str), unit);
    let gap = if wide { 2 } else { 4 };
    value(fb, end + gap, rh.as_ref().map(Buf::as_str), "%");
}

fn wifi(fb: &mut Framebuffer, icon: NetIcon) {
    let arcs = [&a::WIFI_0, &a::WIFI_1, &a::WIFI_2];
    let (dx, dot, lit, on, off) = match icon {
        NetIcon::Hidden => return,
        NetIcon::Online => (0, WHITE, 3, WHITE, 0),
        NetIcon::Local => (0, level::WIFI_LOCAL, 3, level::WIFI_LOCAL, 0),
        NetIcon::Unprovisioned => (-4, level::WIFI_NONE, 3, level::WIFI_NONE, 0),
        NetIcon::Joining(n) => (0, WHITE, n, WHITE, level::WIFI_WAITING),
    };
    bitmap_moved(fb, &a::WIFI_DOT, dx, 0, dot);
    for (arc, i) in arcs.into_iter().zip(0u8..) {
        bitmap_moved(fb, arc, dx, 0, if i < lit { on } else { off });
    }
    if icon == NetIcon::Unprovisioned {
        block(fb, 100, 80, 2, 8, WHITE);
        block(fb, 100, 90, 2, 2, WHITE);
    }
}

const fn small_symbol(mode: ModeView) -> &'static Bitmap {
    match mode {
        ModeView::Auto => &a::MODE_AUTO,
        ModeView::Sleep => &a::MODE_SLEEP,
        ModeView::Level(1) => &a::MODE_LEVEL_1,
        ModeView::Level(2) => &a::MODE_LEVEL_2,
        ModeView::Level(_) => &a::MODE_LEVEL_3,
        ModeView::Favorite(_) => &a::MODE_FAVORITE,
    }
}
