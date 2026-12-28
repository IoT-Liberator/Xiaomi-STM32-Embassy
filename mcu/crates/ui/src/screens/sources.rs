//! Source inspection on 128×96 OLED panels. The page plan and measurement
//! lifetimes are in panel/sources.rs. Comparisons always use one unit per page.

use super::{block, level};
use crate::assets as a;
use crate::fmt::Buf;
use crate::gfx::{Style, bitmap_moved, text, text_right};
use crate::panel::sources::{Name, Page};
use display_core::{Framebuffer, WHITE};
use external_air::Channel;

/// Use the existing antialiased 17-pixel Matter artwork at another position.
pub(super) fn mark(fb: &mut Framebuffer, x: i32) {
    let icon = &a::MATTER_WINDOW;
    bitmap_moved(fb, icon, x - i32::from(icon.x), -i32::from(icon.y), WHITE);
}

/// Truncate by glyph advance, never by byte index. Render an explicit
/// replacement mark for characters absent from the controller's subset.
pub(super) fn label(fb: &mut Framebuffer, name: &Name, x: i32, y: i32, right: i32, gray: u8) {
    let font = &a::TITLE;
    let mut pen = x;
    let chars = name
        .text()
        .chars()
        .map(|c| if font.glyph(c).is_some() { c } else { '?' });
    let width: i32 = chars
        .clone()
        .filter_map(|c| font.glyph(c))
        .map(|g| i32::from(g.adv))
        .sum();
    let room = if x + width > right {
        font.measure("…", 0)
    } else {
        0
    };
    for c in chars {
        let mut bytes = [0; 4];
        let s = c.encode_utf8(&mut bytes);
        let style = Style::new(font, gray);
        if pen + font.measure(s, 0) + room > right {
            text(fb, style, pen, y, "…");
            break;
        }
        pen = text(fb, style, pen, y, s);
    }
}

fn caption(channel: Channel) -> (&'static str, &'static str) {
    match channel {
        Channel::Pm25 => ("PM2.5", "µg/m³"),
        Channel::Pm1 => ("PM1", "µg/m³"),
        Channel::Pm10 => ("PM10", "µg/m³"),
        Channel::Tvoc => ("TVOC", "ppb"),
        Channel::Temperature => ("Temp", "°C"),
        Channel::Humidity => ("RH", "%"),
        Channel::Coarse => ("COARSE", ""),
    }
}

fn value(channel: Channel, reading: Option<i32>) -> Buf<12> {
    let Some(value) = reading else {
        return Buf::format(format_args!("−"));
    };
    if matches!(channel, Channel::Temperature | Channel::Humidity) {
        let sign = if value < 0 { "−" } else { "" };
        let n = value.unsigned_abs();
        if !n.is_multiple_of(10) {
            return Buf::format(format_args!("{sign}{}.{}", n / 10, n % 10));
        }
        return Buf::format(format_args!("{sign}{}", n / 10));
    }
    Buf::format(format_args!("{value}"))
}

pub(crate) fn draw(fb: &mut Framebuffer, page: &Page) {
    fb.clear(0);
    mark(fb, 2);
    block(fb, 2, 19, 124, 1, level::BAR_OFF);
    let muted = Style::new(&a::UNIT, level::LABEL);
    match page {
        Page::Comparison {
            channel,
            rows,
            page,
            count,
        } => {
            let (title, unit) = caption(*channel);
            let end = text(fb, Style::new(&a::TITLE, WHITE), 22, 14, title);
            text(fb, muted, end + 4, 14, unit);
            if *count > 1 {
                let position = Buf::<4>::format(format_args!("{page}/{count}"));
                text_right(
                    fb,
                    Style::new(&a::TITLE, level::LABEL),
                    126,
                    14,
                    position.as_str(),
                );
            }
            for (row, y) in rows.iter().zip([39, 63, 87]) {
                if row.name.text().is_empty() {
                    break;
                }
                let gray = if row.max { WHITE } else { level::LABEL };
                if row.max {
                    block(fb, 2, y - 13, 2, 15, WHITE);
                }
                let style = Style::new(&a::UPDATE, gray);
                let number = value(*channel, row.value);
                let left = 125 - a::UPDATE.measure(number.as_str(), 0);
                label(fb, &row.name, 7, y, left - 3, gray);
                text(fb, style, left, y, number.as_str());
            }
        }
        Page::Details { name, rows, age_s } => {
            let age = age_s.map(|age| Buf::<8>::format(format_args!("{age} s")));
            let s = age.as_ref().map_or("", Buf::as_str);
            label(fb, name, 22, 14, 122 - a::UNIT.measure(s, 0), WHITE);
            text_right(fb, muted, 125, 14, s);
            let compact = rows.iter().flatten().count() > 3;
            let mut y = if compact { 30 } else { 40 };
            for &(channel, reading) in rows.iter().flatten() {
                let (title, unit) = caption(channel);
                let number = value(channel, reading);
                let number = number.as_str();
                let face = if compact || a::UPDATE.measure(number, 0) > 50 {
                    &a::LABEL
                } else {
                    &a::UPDATE
                };
                text(fb, Style::new(&a::LABEL, level::LABEL), 4, y, title);
                text_right(fb, Style::new(face, WHITE), 86, y, number);
                text_right(fb, muted, 125, y, unit);
                y += if compact { 12 } else { 24 };
            }
        }
    }
}
