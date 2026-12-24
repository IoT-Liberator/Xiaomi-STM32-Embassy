//! The screens, each drawn whole into a cleared frame.
//!
//! All five purifiers share them. A [`Profile`] selects the function icons, the reading of the
//! bar and the pictures of the unit. Alerts and confirmations carry no text.

use crate::art::Art;
use crate::assets as a;
use crate::fmt::{Buf, mm_ss};
use crate::gfx::{
    Bitmap, Style, bitmap, bitmap_moved, cut, fill, invert, text, text_centred, text_right,
};
use crate::qr::Qr;
use crate::ring::{Ring, STEPS};
use display_core::{Framebuffer, WHITE};

/// Screen centre.
const CX: i32 = 64;

/// Gray levels of secondary marks. Digits, names and symbols are white.
mod level {
    pub const LABEL: u8 = 11;
    pub const UNIT: u8 = 13;
    pub const LINE: u8 = 8;
    pub const BAR_OFF: u8 = 4;
    pub const WIFI_LOCAL: u8 = 8;
    pub const WIFI_NONE: u8 = 7;
    pub const WIFI_WAITING: u8 = 5;
    pub const SUN_DIM: u8 = 10;
    pub const PERCENT: u8 = 11;
    pub const TIME: u8 = 11;
    pub const HINT: u8 = 12;
}

/// Ring of a held gesture.
const HOLD: Ring = Ring {
    x: 64,
    y: 36,
    radius: 32,
    width: 4,
};
/// Ring of a confirmation, where alerts have their triangle.
const CONFIRM: Ring = Ring {
    x: 107,
    y: 74,
    radius: 17,
    width: 3,
};
/// The turning ring of the boot logo.
const BOOT: Ring = Ring {
    x: 51,
    y: 34,
    radius: 22,
    width: 9,
};

/// The mode, shown as a symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModeView {
    /// Sleep.
    Sleep,
    /// Manual level 1–3.
    Level(u8),
    /// Favorite and its level. Every level has the same symbol.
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

    /// Name under the large symbol.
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
}

/// The Wi-Fi icon at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetIcon {
    /// Not drawn.
    Hidden,
    /// Connected.
    Online,
    /// On the network without a controller: gray.
    Local,
    /// Not set up: gray, with an exclamation mark.
    Unprovisioned,
    /// Connecting: this many arcs lit, 0–3.
    Joining(u8),
}

/// Temperature unit on the main screen.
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

/// What the bar on the right of the main screen measures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BarKind {
    /// The PM2.5 reading itself; the bar has no label.
    #[default]
    Pm25,
    /// PM10 level.
    Pm10,
    /// Gases.
    Tvoc,
}

/// Functions that are switched on, shown beside the PM2.5 label.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Functions {
    /// Ionizer.
    pub ionizer: bool,
    /// Plasma.
    pub plasma: bool,
    /// UV lamp.
    pub uv: bool,
}

/// What the main screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MainView {
    /// PM2.5 in µg/m³, `None` without a reading.
    pub pm25: Option<u16>,
    /// What the bar measures.
    pub bar: BarKind,
    /// Lit segments of the bar, 0–4.
    pub lit: u8,
    /// Mode.
    pub mode: ModeView,
    /// Wi-Fi icon.
    pub net: NetIcon,
    /// Child lock icon.
    pub lock: bool,
    /// Function icons.
    pub functions: Functions,
    /// Temperature, whole degrees of `temp_unit`.
    pub temp: Option<i16>,
    /// Unit of `temp`.
    pub temp_unit: TempUnit,
    /// Relative humidity, %.
    pub rh: Option<u8>,
    /// Seconds left of a commissioning window opened without a code (Matter mark and timer).
    pub window: Option<u32>,
}

/// Main screen: PM2.5 in large digits with the bar beside it, then climate, Wi-Fi and mode.
pub fn main_screen(fb: &mut Framebuffer, v: &MainView) {
    fb.clear(0);
    text(fb, Style::new(&a::LABEL, level::LABEL), 4, 14, "PM2.5");
    let mut x = 44;
    for (on, icon, advance) in [
        (v.functions.ionizer, &a::ION, 19),
        (v.functions.plasma, &a::PLASMA, 18),
        (v.functions.uv, &a::UV, 22),
        (v.lock, &a::LOCK, 14),
    ] {
        if on {
            bitmap_moved(fb, icon, x, 0, WHITE);
            x += advance;
        }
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
    } else {
        let label = match v.bar {
            BarKind::Pm25 => "",
            BarKind::Pm10 => "PM10",
            BarKind::Tvoc => "TVOC",
        };
        text_right(fb, Style::new(&a::SECOND, WHITE), 126, 14, label);
    }
    for i in 0..4u8 {
        let gray = if i < v.lit { WHITE } else { level::BAR_OFF };
        bitmap_moved(fb, &a::BAR, 0, -11 * i32::from(i), gray);
    }
    block(fb, 0, 71, 128, 1, level::LINE);
    climate(fb, v);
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

/// A filled rectangle of `w` by `h` pixels.
fn block(fb: &mut Framebuffer, x: i32, y: i32, w: i32, h: i32, gray: u8) {
    fill(fb, x, y, x + w - 1, y + h - 1, gray);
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

/// The name under a large symbol.
fn name(fb: &mut Framebuffer, s: &str) {
    text_centred(fb, Style::new(&a::NAME, WHITE), CX, 91, s);
}

/// The new mode: its symbol, large, and its name.
pub fn mode(fb: &mut Framebuffer, mode: ModeView) {
    fb.clear(0);
    let symbol = match mode {
        ModeView::Auto => &a::MODE_BIG_AUTO,
        ModeView::Sleep => &a::MODE_BIG_SLEEP,
        ModeView::Level(1) => &a::MODE_BIG_LEVEL_1,
        ModeView::Level(2) => &a::MODE_BIG_LEVEL_2,
        ModeView::Level(_) => &a::MODE_BIG_LEVEL_3,
        ModeView::Favorite(_) => &a::MODE_BIG_FAVORITE,
    };
    bitmap(fb, &a::MODE_BIG_RING, WHITE);
    bitmap(fb, symbol, WHITE);
    name(fb, mode.name());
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

/// The new brightness: a sun and two steps.
pub fn brightness(fb: &mut Framebuffer, b: BrightnessView) {
    fb.clear(0);
    let (sun, gray, lit) = match b {
        BrightnessView::Off => (&a::SUN_OFF, WHITE, 0),
        BrightnessView::Dim => (&a::SUN, level::SUN_DIM, 1),
        BrightnessView::Bright => (&a::SUN, WHITE, 2),
    };
    bitmap(fb, sun, gray);
    for i in 0..2 {
        let gray = if i < lit { WHITE } else { level::BAR_OFF };
        bitmap_moved(fb, &a::SUN_BAR, 20 * i, 0, gray);
    }
}

/// A picture alone on the screen.
pub fn picture(fb: &mut Framebuffer, bm: &Bitmap) {
    fb.clear(0);
    bitmap(fb, bm, WHITE);
}

/// The padlock, closed or open, and its name.
pub fn child_lock(fb: &mut Framebuffer, on: bool) {
    picture(fb, if on { &a::LOCK_BIG } else { &a::LOCK_BIG_OPEN });
    name(fb, if on { "Child lock" } else { "Unlocked" });
}

/// The action inside the ring of a held gesture.
#[derive(Clone, Copy, Debug)]
pub enum HoldIcon {
    /// A picture.
    Picture(&'static Bitmap),
    /// A picture with an open padlock beside the ring: the hold takes the child lock off too.
    Unlock(&'static Bitmap),
    /// Seconds left.
    Countdown(u8),
}

/// A held gesture: the ring filled to `steps`, the action inside it and its name below.
pub fn hold(fb: &mut Framebuffer, title: &str, icon: HoldIcon, steps: u16) {
    fb.clear(0);
    HOLD.draw(fb, steps);
    match icon {
        HoldIcon::Picture(bm) => bitmap(fb, bm, WHITE),
        HoldIcon::Unlock(bm) => {
            bitmap(fb, bm, WHITE);
            bitmap(fb, &a::UNLOCK, WHITE);
        }
        HoldIcon::Countdown(secs) => {
            let s = Buf::<4>::format(format_args!("{secs}"));
            text_centred(fb, Style::new(&a::PERCENT, WHITE), CX, 47, s.as_str());
        }
    }
    text_centred(fb, Style::new(&a::TITLE, WHITE), CX, 89, title);
}

/// An action that waits for a tap: its picture and a ring that empties.
pub fn confirm(fb: &mut Framebuffer, bm: &Bitmap, dx: i32, steps: u16) {
    fb.clear(0);
    bitmap_moved(fb, bm, dx, 0, WHITE);
    CONFIRM.clear(fb, 3);
    CONFIRM.draw(fb, steps);
    bitmap(fb, &a::RESTART_SMALL, WHITE);
}

/// The sign in the warning triangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sign {
    /// An exclamation mark.
    Alert,
    /// A question mark.
    Unknown,
}

/// The warning triangle, always in the same place, on a black edge one pixel wide.
fn badge(fb: &mut Framebuffer, sign: Sign) {
    cut(fb, &a::BADGE_EDGE);
    let bm = match sign {
        Sign::Alert => &a::BADGE_ALERT,
        Sign::Unknown => &a::BADGE_UNKNOWN,
    };
    bitmap(fb, bm, WHITE);
}

/// An alert: a picture, moved by `dx`, and the triangle.
pub fn alert(fb: &mut Framebuffer, bm: &Bitmap, dx: i32, sign: Sign) {
    fb.clear(0);
    bitmap_moved(fb, bm, dx, 0, WHITE);
    badge(fb, sign);
}

/// A filter whose tag was not read.
pub fn filter_unknown(fb: &mut Framebuffer) {
    alert(fb, &a::FILTER, 24, Sign::Unknown);
}

/// The alert of an open door or cover. A model without the picture shows its other opening.
pub fn open(fb: &mut Framebuffer, art: &Art, cover: bool) {
    let (first, second) = if cover {
        (art.cover, art.door)
    } else {
        (art.door, art.cover)
    };
    alert(fb, first.or(second).unwrap_or(art.fan), 0, Sign::Alert);
}

/// Factory reset running.
pub fn resetting(fb: &mut Framebuffer) {
    let steps = STEPS * 3 / 10;
    hold(fb, "Resetting", HoldIcon::Picture(&a::RESTART), steps);
}

/// Firmware update in progress, with the percentage when known.
pub fn update(fb: &mut Framebuffer, percent: Option<u8>) {
    picture(fb, &a::UPDATE_ARROW);
    bitmap(fb, &a::UPDATE_BAR, WHITE);
    if let Some(p) = percent.map(|p| p.min(100)) {
        let w = (98 * i32::from(p) + 50) / 100;
        if w >= 4 {
            // Round ends, straight middle.
            block(fb, 17, 50, w - 4, 4, WHITE);
            for (x, h) in [(15, 2), (16, 4), (13 + w, 4), (14 + w, 2)] {
                block(fb, x, 52 - h / 2, 1, h, WHITE);
            }
        }
        let s = Buf::<6>::format(format_args!("{p}%"));
        text_centred(fb, Style::new(&a::UPDATE, WHITE), CX, 75, s.as_str());
    }
    let hint = Style::new(&a::LABEL, level::HINT);
    text_centred(fb, hint, CX, 91, "Do not unplug");
}

/// Boot logo `ms` after its start: it brightens for a second, then its ring turns.
pub fn boot(fb: &mut Framebuffer, ms: u32) {
    /// Bright end of the ring while it rests, 12 degrees.
    const REST: u32 = 17;
    let gray = u8::try_from((ms * 15 / 1000).min(15)).unwrap_or(WHITE);
    let turned = ms.saturating_sub(1000) % 1200 * u32::from(STEPS) / 1200;
    let head = (REST + turned) % u32::from(STEPS);
    fb.clear(0);
    bitmap(fb, &a::BOOT_LOGO, gray);
    BOOT.boot(fb, u16::try_from(head).unwrap_or(0), gray);
}

/// Filter life. A worn filter has the warning triangle.
pub fn filter_life(fb: &mut Framebuffer, percent: u8) {
    let p = percent.min(100);
    picture(fb, &a::FILTER);
    bitmap(fb, &a::FILTER_BAR, WHITE);
    let h = (58 * i32::from(p) + 50) / 100;
    block(fb, 63, 77 - h, 5, h, WHITE);
    let font = if p < 100 {
        &a::PERCENT
    } else {
        &a::PERCENT_100
    };
    let s = Buf::<4>::format(format_args!("{p}"));
    let end = text(fb, Style::new(font, WHITE).tracked(-1), 73, 57, s.as_str());
    let sign = Style::new(&a::PERCENT_SIGN, level::PERCENT);
    text(fb, sign, end + 1, 58, "%");
    if p == 0 {
        badge(fb, Sign::Alert);
    }
}

/// No free controller slot: the Matter mark and the warning triangle.
pub fn no_slot(fb: &mut Framebuffer) {
    alert(fb, &a::MATTER_NO_SLOT, 0, Sign::Alert);
}

/// Identify: the Matter mark in a ring. The caller blinks it.
pub fn identify(fb: &mut Framebuffer) {
    picture(fb, &a::IDENTIFY_RING);
    bitmap(fb, &a::MATTER_IDENTIFY, WHITE);
}

/// The 11 digits of a manual code in the groups people read out: 4, 3 and 4.
fn groups(manual: &str) -> [&str; 3] {
    [manual.get(..4), manual.get(4..7), manual.get(7..11)].map(Option::unwrap_or_default)
}

/// Pairing page: the QR code on the left; the Matter mark, the 11-digit code and the time left on
/// the right. Dark on white, as phone cameras expect it, for the whole panel.
pub fn pairing(fb: &mut Framebuffer, qr: &Qr, manual: &str, secs_left: u32) {
    fb.clear(0);
    let scale = i32::from(qr.scale());
    let side = i32::from(qr.side()) * scale;
    let (x0, y0) = ((87 - side) / 2, (96 - side) / 2);
    for my in 0..qr.side() {
        for mx in 0..qr.side() {
            if qr.dark(mx, my) {
                let (x, y) = (x0 + i32::from(mx) * scale, y0 + i32::from(my) * scale);
                block(fb, x, y, scale, scale, WHITE);
            }
        }
    }
    bitmap(fb, &a::MATTER_QR, WHITE);
    if manual.len() == 11 {
        for (g, y) in groups(manual).into_iter().zip([43, 61, 79]) {
            text_centred(fb, Style::new(&a::CODE, WHITE), 107, y, g);
        }
    }
    let time = Style::new(&a::CODE_TIME, level::TIME);
    text_centred(fb, time, 107, 91, mm_ss(secs_left).as_str());
    invert(fb);
}

/// Second pairing page: the manual code in large digits, 4-3-4, or three rows of seven for the
/// 21-digit form. The Matter mark and the time left are on the left.
pub fn pairing_code(fb: &mut Framebuffer, manual: &str, secs_left: u32) {
    let left = mm_ss(secs_left);
    let long = manual.len() == 21;
    let (mark, x, y, time) = if long {
        (&a::MATTER_CODE_21, 16, 66, &a::UNIT)
    } else {
        (&a::MATTER_CODE, 20, 68, &a::LABEL)
    };
    picture(fb, mark);
    text_centred(fb, Style::new(time, level::HINT), x, y, left.as_str());
    let (rows, x, style) = if long {
        let row = |i: usize| manual.get(i * 7..i * 7 + 7).unwrap_or_default();
        let style = Style::new(&a::CODE_21, WHITE).tracked(-1);
        ([row(0), row(1), row(2)], 79, style)
    } else {
        (groups(manual), 82, Style::new(&a::CODE_BIG, WHITE))
    };
    for (row, y) in rows.into_iter().zip([29, 57, 85]) {
        text_centred(fb, style, x, y, row);
    }
}
