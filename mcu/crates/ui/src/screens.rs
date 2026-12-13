//! The screens, each drawn whole into a cleared frame. Positions and gray levels follow the
//! mockups of the OLED specification (Inter, 16 gray levels, 128×96).

use crate::Profile;
use display_core::{Framebuffer, WHITE};

use crate::assets as a;
use crate::fmt::{Buf, mm_ss};
use crate::gfx::{
    Bitmap, bitmap, bitmap_at, coverage, fill, lighten, outline, scale, text, text_centred,
    text_right,
};
use crate::qr::Qr;
use crate::ring;

/// Screen centre, in half pixels.
const CX2: i32 = 128;

/// What the mode label and the mode list show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeView {
    /// Sleep.
    Sleep,
    /// Manual level 1–3.
    Level(u8),
    /// Favorite, with its level shown on the main screen.
    Favorite(u8),
    /// Auto.
    Auto,
}

impl ModeView {
    /// The stock touch order: Sleep → 1 → 2 → 3 → Favorite → Auto → Sleep.
    pub const CYCLE: [Self; 6] = [
        Self::Sleep,
        Self::Level(1),
        Self::Level(2),
        Self::Level(3),
        Self::Favorite(0),
        Self::Auto,
    ];

    /// Name in the mode list.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sleep => "Sleep",
            Self::Level(1) => "Level 1",
            Self::Level(2) => "Level 2",
            Self::Level(_) => "Level 3",
            Self::Favorite(_) => "Favorite",
            Self::Auto => "Auto",
        }
    }

    /// Position in [`ModeView::CYCLE`].
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Self::Sleep => 0,
            Self::Level(1) => 1,
            Self::Level(2) => 2,
            Self::Level(_) => 3,
            Self::Favorite(_) => 4,
            Self::Auto => 5,
        }
    }

    /// Label on the main screen ("Favorite 9" carries the level).
    #[must_use]
    pub fn label(self) -> Buf<12> {
        match self {
            Self::Favorite(level) => Buf::format(format_args!("Favorite {level}")),
            other => Buf::format(format_args!("{}", other.name())),
        }
    }
}

/// The Wi-Fi icon after blinking has been applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetIcon {
    /// Not drawn.
    Hidden,
    /// Drawn at a gray level.
    Shown(u8),
}

/// Temperature unit on the main screen (MIIO 15:12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TempUnit {
    /// Degrees Celsius.
    #[default]
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}
impl TempUnit {
    /// Whole degrees in this unit from tenths of a degree Celsius, rounded half away from zero.
    #[must_use]
    pub fn from_tenths_c(self, tenths: i16) -> i16 {
        let tenths = i32::from(tenths);
        let scaled = match self {
            Self::Celsius => tenths,
            // °F × 10 = °C × 10 × 9 / 5 + 320; rounded once, at the end.
            Self::Fahrenheit => tenths * 9 / 5 + 320,
        };
        let whole = (scaled + if scaled < 0 { -5 } else { 5 }) / 10;
        i16::try_from(whole).unwrap_or(if whole < 0 { i16::MIN } else { i16::MAX })
    }
    const fn suffix(self) -> &'static str {
        match self {
            Self::Celsius => "\u{b0}C",
            Self::Fahrenheit => "\u{b0}F",
        }
    }
}

/// What the main screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainView {
    /// PM2.5 in µg/m³, `None` without a reading.
    pub pm25: Option<u16>,
    /// Band lit on the bar, 0–3 (hysteresis applied by the caller).
    pub band: u8,
    /// Mode label.
    pub mode: ModeView,
    /// Wi-Fi icon.
    pub net: NetIcon,
    /// Child lock icon.
    pub lock: bool,
    /// Temperature, whole degrees of `temp_unit`.
    pub temp: Option<i16>,
    /// Unit of `temp`.
    pub temp_unit: TempUnit,
    /// Relative humidity, %.
    pub rh: Option<u8>,
    /// Seconds left of a commissioning window opened without a code (Matter mark and timer).
    pub window: Option<u32>,
}

/// Gray levels. The panel's linear gray table makes anything below 15 much darker than the mockups
/// (0–255) suggest, so text, values and frames are white; only secondary marks stay gray (bench,
/// 2026-12-04).
mod level {
    pub const LABEL: u8 = 15;
    pub const HEADING: u8 = 15;
    pub const UNIT: u8 = 15;
    pub const CLIMATE: u8 = 15;
    pub const BAR: u8 = 8;
    pub const DIM_ITEM: u8 = 9;
    pub const SECOND: u8 = 15;
    pub const HINT: u8 = 11;
    pub const OFF_BAR: u8 = 8;
    pub const FRAME: u8 = 15;
    pub const PERCENT: u8 = 15;
    /// Wi-Fi icon without a controller.
    pub const NET_LOCAL: u8 = 11;
    /// Wi-Fi icon while connecting.
    pub const NET_CONNECTING: u8 = 15;
    pub const TIMER: u8 = 15;
}

pub use level::{NET_CONNECTING, NET_LOCAL};

/// Main screen: Wi-Fi, mode and lock on top, PM2.5 in large digits, the band bar, climate.
pub fn main_screen(fb: &mut Framebuffer, v: &MainView) {
    main_screen_for(fb, v, Profile::THREE_H);
}

pub(crate) fn main_screen_for(fb: &mut Framebuffer, v: &MainView, profile: Profile) {
    fb.clear(0);
    if let NetIcon::Shown(l) = v.net {
        bitmap(fb, &a::WIFI, l);
    }
    text_centred(
        fb,
        &a::REGULAR_10,
        CX2,
        1,
        profile.label(v.mode).as_str(),
        level::LABEL,
    );
    if v.lock {
        bitmap(fb, &a::LOCK_SMALL, WHITE);
    }
    match v.pm25 {
        Some(pm) if pm < 1000 => {
            let s = Buf::<8>::format(format_args!("{pm}"));
            text_centred(fb, &a::EXTRALIGHT_42, CX2, 12, s.as_str(), WHITE);
        }
        Some(pm) => {
            let s = Buf::<8>::format(format_args!("{}", pm.min(9999)));
            text_centred(fb, &a::EXTRALIGHT_34, CX2, 12, s.as_str(), WHITE);
        }
        None => text_centred(fb, &a::EXTRALIGHT_42, CX2, 12, "--", WHITE),
    }
    band_bar(fb, v.band, 66);
    text_centred(
        fb,
        &a::REGULAR_8,
        CX2,
        71,
        "PM2.5  \u{b5}g/m\u{b3}",
        level::UNIT,
    );
    if let Some(t) = v.temp {
        let s = Buf::<8>::format(format_args!("{t}{}", v.temp_unit.suffix()));
        text(fb, &a::REGULAR_9, 3, 84, s.as_str(), level::CLIMATE);
    }
    if let Some(rh) = v.rh {
        let s = Buf::<8>::format(format_args!("{rh}%"));
        text_right(fb, &a::REGULAR_9, 125, 84, s.as_str(), level::CLIMATE);
    }
    if let Some(secs) = v.window {
        // Bottom centre, between temperature and humidity: the Matter mark, then the time left.
        let t = mm_ss(secs);
        let w = i32::from(a::MATTER_LOGO.w) + 3 + a::REGULAR_9.measure(t.as_str());
        let x = 64 - w / 2;
        bitmap_at(fb, &a::MATTER_LOGO, x, 80, WHITE);
        text(
            fb,
            &a::REGULAR_9,
            x + i32::from(a::MATTER_LOGO.w) + 3,
            84,
            t.as_str(),
            level::TIMER,
        );
    }
}

/// Four bands (0–35, 36–75, 76–150, above 150), the current one lit.
fn band_bar(fb: &mut Framebuffer, band: u8, y: i32) {
    for i in 0..4 {
        let x = 32 + i * 16;
        fill(fb, x, y, x + 13, y + 1, level::BAR);
    }
    let x = 32 + i32::from(band.min(3)) * 16;
    fill(fb, x, y - 1, x + 13, y + 2, WHITE);
}

/// Mode list shown on a short touch: the previous, current and next mode in the cycle, the
/// current one framed.
pub fn mode_list(fb: &mut Framebuffer, cur: ModeView) {
    mode_list_for(fb, cur, Profile::THREE_H);
}

pub(crate) fn mode_list_for(fb: &mut Framebuffer, cur: ModeView, profile: Profile) {
    fb.clear(0);
    text_centred(fb, &a::REGULAR_10, CX2, 4, "Mode", level::HEADING);
    let cycle = profile.cycle();
    let n = cycle.len();
    let i = profile.index(cur);
    let rows = [(i + n - 1) % n, i, (i + 1) % n];
    for (row, &m) in rows.iter().enumerate() {
        let y = 22 + 24 * i32::try_from(row).unwrap_or(0);
        let name = cycle.get(m).map_or("", |m| m.name());
        if row == 1 {
            bitmap_at(
                fb,
                &a::SELECT_FRAME,
                i32::from(a::SELECT_FRAME.x),
                y - 22 + i32::from(a::SELECT_FRAME.y),
                WHITE,
            );
            text_centred(fb, &a::REGULAR_16, CX2, y + 1, name, WHITE);
        } else {
            text_centred(fb, &a::LIGHT_12, CX2, y + 3, name, level::DIM_ITEM);
        }
    }
}

/// Panel brightness steps as the back button cycles them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrightnessView {
    /// Panel off.
    Off,
    /// Low.
    Dim,
    /// Full.
    Bright,
}

/// Brightness feedback: two bars and the name of the step.
pub fn brightness(fb: &mut Framebuffer, b: BrightnessView) {
    fb.clear(0);
    text_centred(fb, &a::REGULAR_10, CX2, 4, "Brightness", level::HEADING);
    let lit = match b {
        BrightnessView::Off => 0,
        BrightnessView::Dim => 1,
        BrightnessView::Bright => 2,
    };
    for i in 0..2 {
        let x = 46 + i * 22;
        let h = 10 + i * 10;
        if lit > i {
            fill(fb, x, 56 - h, x + 14, 56, WHITE);
        } else {
            outline(fb, x, 56 - h, x + 14, 56, level::OFF_BAR);
        }
    }
    let name = match b {
        BrightnessView::Off => "Off",
        BrightnessView::Dim => "Dim",
        BrightnessView::Bright => "Bright",
    };
    text_centred(fb, &a::REGULAR_16, CX2, 64, name, WHITE);
}

/// A held gesture: the ring filled to `steps`, an optional countdown inside it, the action that
/// releasing applies and a hint below.
pub fn hold(fb: &mut Framebuffer, title: &str, hint: &str, steps: u16, countdown: Option<u8>) {
    fb.clear(0);
    ring::draw(fb, steps);
    if let Some(s) = countdown {
        let s = Buf::<4>::format(format_args!("{s}"));
        text_centred(fb, &a::LIGHT_22, CX2, 23, s.as_str(), WHITE);
    }
    text_centred(fb, &a::MEDIUM_12, CX2, 70, title, WHITE);
    text_centred(fb, &a::REGULAR_8, CX2, 84, hint, level::HINT);
}

/// A new action that needs a tap: title, the button and the seconds left.
pub fn confirm(fb: &mut Framebuffer, title: &str, secs_left: u8) {
    fb.clear(0);
    text_centred(fb, &a::MEDIUM_13, CX2, 8, title, WHITE);
    bitmap(fb, &a::CONFIRM_FRAME, WHITE);
    text_centred(fb, &a::REGULAR_11, CX2, 40, "Tap to confirm", WHITE);
    let s = Buf::<16>::format(format_args!("cancels in {secs_left} s"));
    text_centred(fb, &a::LIGHT_9, CX2, 72, s.as_str(), level::TIMER);
}

/// Icon of a message screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// Padlock.
    Lock,
    /// Open filter door.
    Door,
    /// Warning triangle.
    Warning,
}

/// A message: optional icon, a first line, an optional second line and up to two hint lines.
pub fn message(
    fb: &mut Framebuffer,
    icon: Option<Icon>,
    first: &str,
    second: &str,
    hints: [&str; 2],
) {
    fb.clear(0);
    let y = match icon {
        None => 24,
        Some(Icon::Lock) => {
            bitmap(fb, &a::LOCK_BIG, WHITE);
            38
        }
        Some(Icon::Door) => {
            bitmap(fb, &a::DOOR, WHITE);
            44
        }
        Some(Icon::Warning) => {
            bitmap(fb, &a::WARNING, WHITE);
            42
        }
    };
    text_centred(fb, &a::REGULAR_12, CX2, y, first, WHITE);
    if !second.is_empty() {
        text_centred(fb, &a::LIGHT_10, CX2, y + 15, second, level::SECOND);
    }
    for (j, h) in hints.iter().enumerate() {
        if !h.is_empty() {
            let dy = 10 * i32::try_from(j).unwrap_or(0);
            text_centred(fb, &a::REGULAR_8, CX2, 74 + dy, h, level::HINT);
        }
    }
}

/// Firmware update in progress, with the percentage when known.
pub fn update(fb: &mut Framebuffer, percent: Option<u8>) {
    fb.clear(0);
    text_centred(fb, &a::REGULAR_14, CX2, 14, "Updating", WHITE);
    bitmap(fb, &a::UPDATE_FRAME, level::FRAME);
    if let Some(p) = percent {
        let p = p.min(100);
        progress_fill(fb, 18, 48, 91 * i32::from(p) / 100);
        let s = Buf::<6>::format(format_args!("{p}%"));
        text_centred(fb, &a::REGULAR_10, CX2, 60, s.as_str(), level::PERCENT);
    }
    text_centred(fb, &a::REGULAR_8, CX2, 80, "Do not unplug", level::HINT);
}

/// A rounded bar `w` px long: the ends from the prerendered bar, the middle solid.
fn progress_fill(fb: &mut Framebuffer, x: i32, y: i32, w: i32) {
    let end: &Bitmap = &a::BAR_END_LEFT;
    let cap = 3;
    if w < 2 * cap {
        return;
    }
    let mid_col = u16::try_from(cap).unwrap_or(0);
    for col in 0..w {
        let src = if col < cap {
            u16::try_from(col).unwrap_or(0)
        } else if col >= w - cap {
            u16::try_from(w - 1 - col).unwrap_or(0)
        } else {
            mid_col
        };
        for row in 0..end.h {
            let c = coverage(end.data, end.w, src, row);
            if c != 0 {
                lighten(fb, x + col, y + i32::from(row), scale(c, WHITE));
            }
        }
    }
}

/// Boot logo.
pub fn boot(fb: &mut Framebuffer) {
    fb.clear(0);
    bitmap(fb, &a::BOOT_LOGO, WHITE);
    text_centred(fb, &a::REGULAR_12, CX2, 64, "Air Purifier", level::LABEL);
}

/// Filter life, shown at power on.
pub fn filter_life(fb: &mut Framebuffer, percent: u8) {
    fb.clear(0);
    text_centred(fb, &a::LIGHT_16, CX2, 4, "Filter", WHITE);
    text_centred(fb, &a::LIGHT_16, CX2, 22, "remaining", WHITE);
    let s = Buf::<6>::format(format_args!("{}%", percent.min(100)));
    text_centred(fb, &a::EXTRALIGHT_40, CX2, 42, s.as_str(), WHITE);
}

/// Pairing page: the QR code on the left, the code column on the right (Matter logo, the
/// 11-digit code in groups 4-4-3, time left). Black background with the column drawn light; the
/// QR alone sits on a white box with a 4 px quiet zone, dark modules on white. Phone cameras read
/// it reliably on the bench, and the mostly dark page shows panel burn-in less than a white one.
pub fn pairing(fb: &mut Framebuffer, qr: &Qr, manual: &str, secs_left: u32) {
    const QUIET: i32 = 4;
    fb.clear(0);
    let sc = i32::from(qr.scale());
    let side = i32::from(qr.side()) * sc;
    let (x0, y0) = (12, (96 - side) / 2);
    fill(
        fb,
        x0 - QUIET,
        y0 - QUIET,
        x0 + side + QUIET - 1,
        y0 + side + QUIET - 1,
        WHITE,
    );
    for my in 0..qr.side() {
        for mx in 0..qr.side() {
            if qr.dark(mx, my) {
                let x = x0 + i32::from(mx) * sc;
                let y = y0 + i32::from(my) * sc;
                fill(fb, x, y, x + sc - 1, y + sc - 1, 0);
            }
        }
    }
    let (frame, bx0) = if qr.side() <= 21 {
        (&a::CODE_FRAME_V1, x0 + side + 12)
    } else {
        (&a::CODE_FRAME_V2, x0 + side + 12)
    };
    bitmap(fb, frame, WHITE);
    // Column centre: halfway between the frame's left edge and the right edge of the panel.
    let cx2 = bx0 + 128;
    let logo_x = (cx2 - 16).div_euclid(2);
    bitmap_at(fb, &a::MATTER_LOGO, logo_x, 7, WHITE);
    if manual.len() == 11 {
        let groups = [manual.get(0..4), manual.get(4..8), manual.get(8..11)];
        for (i, g) in groups.iter().enumerate() {
            let y = 26 + 17 * i32::try_from(i).unwrap_or(0);
            text_centred(fb, &a::MEDIUM_13, cx2, y, g.unwrap_or(""), WHITE);
        }
    }
    text_centred(
        fb,
        &a::REGULAR_9,
        cx2,
        78,
        mm_ss(secs_left).as_str(),
        level::TIMER,
    );
}

/// Second pairing page: the manual code in large digits (4-3-4), or three rows of seven for
/// the 21-digit form.
pub fn pairing_code(fb: &mut Framebuffer, manual: &str, secs_left: u32) {
    fb.clear(0);
    text_centred(fb, &a::REGULAR_10, CX2, 2, "Pairing code", level::CLIMATE);
    if manual.len() == 21 {
        for i in 0..3 {
            let g = manual.get(i * 7..i * 7 + 7).unwrap_or("");
            let y = 20 + 22 * i32::try_from(i).unwrap_or(0);
            text_centred(fb, &a::LIGHT_16, CX2, y, g, WHITE);
        }
    } else {
        let groups = [manual.get(0..4), manual.get(4..7), manual.get(7..11)];
        for (i, g) in groups.iter().enumerate() {
            let y = 18 + 24 * i32::try_from(i).unwrap_or(0);
            text_centred(fb, &a::LIGHT_22, CX2, y, g.unwrap_or(""), WHITE);
        }
    }
    text(
        fb,
        &a::REGULAR_9,
        104,
        82,
        mm_ss(secs_left).as_str(),
        level::HINT,
    );
}
