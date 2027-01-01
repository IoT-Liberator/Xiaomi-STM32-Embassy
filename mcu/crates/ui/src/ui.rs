//! The layer stack: which screen is on top, how bright the panel is, and the timers behind
//! them. Pure logic over a millisecond clock; the firmware calls [`Ui::render`] on a tick and
//! sends the frame when it changed.
//!
//! Order, top first: update, gesture feedback ([`Overlay`]), motor fault, open door, pairing
//! QR, boot logo, main screen. A window opened without a code is no layer: the main screen
//! carries a Matter mark and the time left. A fault or an open door clears the pairing QR for good (it comes
//! back only with a new request) and any feedback that does not belong on those screens.

use crate::feedback::draw_overlay;
use crate::gfx;
use crate::screens::{self, BarKind, BarView, BrightnessView, MainView, ModeView};
use crate::{Profile, SecondaryReading};
use display_core::{Brightness, Framebuffer};

mod pairing;

pub use crate::feedback::{ConfirmAction, Function, HOLD_LIMIT_MS, HoldAction, Note, Overlay};
pub use crate::status::{NetUi, Status, net_icon};
use pairing::Pairing;
pub use pairing::{QR_MAX_S, QrRefused};

/// Panel on after a local input when it would otherwise be off (stock: 10 s).
pub const WAKE_MS: u64 = 10_000;
/// Idle time before bright drops to dim.
pub const IDLE_DIM_MS: u64 = 5 * 60_000;
/// Boot logo: a second to brighten and two turns of its ring.
pub const BOOT_MS: u64 = 3_400;
/// Interval of the burn-in shift.
pub const SHIFT_MS: u64 = 2 * 60_000;

/// Longest identify, seconds (MIIO 91:21).
pub const IDENTIFY_MAX_S: u32 = link_service::IDENTIFY_MAX_S as u32;
/// Identify: the panel is lit for this long, then dark for as long.
pub use link_service::IDENTIFY_BLINK_MS;

/// Mass-concentration display band edges in µg/m³.
pub const BAND_EDGES: [u16; 3] = purifier_core::indicator::DISPLAY_PM_EDGES;
/// PM2.5 band hysteresis in µg/m³.
pub const BAND_HYSTERESIS: u16 = 3;

/// Burn-in offsets, one step per [`SHIFT_MS`]. Every one keeps the whole main screen visible.
const SHIFTS: [(i32, i32); 8] = [
    (0, 0),
    (1, -1),
    (0, -2),
    (-1, -2),
    (-2, -1),
    (-2, 0),
    (-1, 1),
    (1, 0),
];

/// The screen state.
#[derive(Clone)]
pub struct Ui {
    profile: Profile,
    /// Feedback, visible from `.1` until `.2`.
    overlay: Option<(Overlay, u64, u64)>,
    pairing: Option<Pairing>,
    window_until: Option<u64>,
    /// Identify blinks the panel from `.0` until `.1`.
    identify: link_service::Identify,
    boot: Option<u64>,
    awake_until: u64,
    last_input: u64,
    band: u8,
    blocked: bool,
    // Source pages cannot resume after local input or a higher-priority layer.
    dismissed: Option<u64>,
}

/// What a render decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Panel brightness for this frame.
    pub brightness: Brightness,
}

impl Ui {
    /// The same capabilities drive the mode preview and its screen.
    #[must_use]
    pub const fn profile(&self) -> Profile {
        self.profile
    }

    /// Start with a product's supported modes and pictures.
    #[must_use]
    pub const fn with_profile(profile: Profile) -> Self {
        Self {
            profile,
            overlay: None,
            pairing: None,
            window_until: None,
            identify: link_service::Identify::OFF,
            boot: None,
            awake_until: 0,
            last_input: 0,
            band: 0,
            blocked: false,
            dismissed: None,
        }
    }

    /// Show the boot logo from `now`.
    pub fn boot(&mut self, now: u64) {
        self.boot = Some(now);
        self.last_input = now;
    }

    /// A local input (touch, button, door): wakes the panel and restarts the idle timer.
    /// Network changes do not call this: they change the state silently.
    pub fn input(&mut self, now: u64) {
        self.dismissed = Some(now);
        self.awake_until = now.saturating_add(WAKE_MS);
        self.last_input = now;
    }

    /// Whether the panel is dark or dimmed for idleness, so that a touch should only wake it
    /// (stock: the first touch on a dark or dimmed screen does nothing else).
    #[must_use]
    pub fn asleep(&self, now: u64, st: &Status) -> bool {
        match self.brightness(now, st, Layer::Main) {
            Brightness::Off => true,
            Brightness::Dim => st.brightness == BrightnessView::Bright,
            Brightness::Bright => false,
        }
    }

    /// Show feedback from the input layer.
    pub fn show(&mut self, overlay: Overlay, now: u64) {
        // The filter comes after the boot logo, everything else at once.
        let filter = matches!(
            overlay,
            Overlay::Note(Note::FilterLife(_) | Note::FilterUnknown)
        );
        let from = match self.boot {
            Some(boot) if filter => now.max(boot.saturating_add(BOOT_MS)),
            _ => now,
        };
        self.overlay = Some((overlay, from, from.saturating_add(overlay.duration_ms())));
    }

    /// A tag may be read again while a reset result is on screen.
    /// Keep the original display deadline when the account reconciles.
    pub(crate) fn refresh_filter(&mut self, percent: Option<u8>) {
        if let Some((Overlay::Note(note @ (Note::FilterLife(_) | Note::FilterUnknown)), ..)) =
            &mut self.overlay
        {
            *note = percent.map_or(Note::FilterUnknown, Note::FilterLife);
        }
    }

    /// Remove the feedback.
    pub fn clear(&mut self) {
        self.overlay = None;
    }

    /// The feedback on screen, if any.
    #[must_use]
    pub fn overlay(&self, now: u64) -> Option<Overlay> {
        self.overlay
            .filter(|&(_, from, until)| (from..until).contains(&now))
            .map(|(o, ..)| o)
    }

    /// Blink the panel for `seconds` (at most [`IDENTIFY_MAX_S`]) so that it can be found; 0
    /// stops. A new request restarts the blinking.
    pub fn identify(&mut self, seconds: u32, now: u64) {
        self.identify.start(now, seconds);
    }

    /// Whether identify is blinking the panel.
    #[must_use]
    pub fn identifying(&self, now: u64) -> bool {
        self.identify.phase(now).is_some()
    }

    fn awake(&self, now: u64) -> bool {
        now < self.awake_until
    }

    pub(crate) fn update_band(&mut self, pm: Option<u16>) -> u8 {
        let Some(pm) = pm else { return self.band };
        let mut band = 0;
        for (i, &edge) in BAND_EDGES.iter().enumerate() {
            let lit = u8::try_from(i).unwrap_or(u8::MAX) < self.band;
            let edge = if lit {
                edge.saturating_sub(BAND_HYSTERESIS)
            } else {
                edge
            };
            if pm > edge {
                band = u8::try_from(i + 1).unwrap_or(3);
            }
        }
        self.band = band;
        band
    }

    fn brightness(&self, now: u64, st: &Status, layer: Layer) -> Brightness {
        let setting = match st.brightness {
            BrightnessView::Off => Brightness::Off,
            BrightnessView::Dim => Brightness::Dim,
            BrightnessView::Bright => Brightness::Bright,
        };
        let woken = if setting == Brightness::Off {
            Brightness::Dim
        } else {
            setting
        };
        let lit = match layer {
            Layer::Qr | Layer::Boot => return Brightness::Bright,
            Layer::Update | Layer::Fault | Layer::Door => {
                return if setting == Brightness::Off {
                    Brightness::Bright
                } else {
                    setting
                };
            }
            Layer::Overlay => woken,
            Layer::Main => {
                // Powered off the main screen stays dark, even after a touch: readings still
                // go out over the link, but the panel shows only feedback and alerts.
                if !st.powered {
                    return Brightness::Off;
                }
                let dark = st.mode == ModeView::Sleep || setting == Brightness::Off;
                if dark && !self.awake(now) {
                    return Brightness::Off;
                }
                woken
            }
        };
        // Idle dimming spares the screens that ask for attention (handled above).
        if lit == Brightness::Bright && now.saturating_sub(self.last_input) >= IDLE_DIM_MS {
            Brightness::Dim
        } else {
            lit
        }
    }

    /// Keep timeouts and fault transitions current even without a working display.
    pub fn maintain(&mut self, now: u64, status: Option<&Status>) {
        if self.pairing.as_ref().is_some_and(|p| now >= p.until_ms) {
            self.wipe_pairing();
        }
        if self.window_left(now).is_none() {
            self.window_until = None;
        }
        let Some(st) = status else { return };
        let blocked = st.fault.is_some() || st.door_open || st.cover_open;
        if blocked && !self.blocked {
            // The code goes for good; the mark of a window without a code comes back with the
            // main screen while the window lasts.
            self.wipe_pairing();
            if self.overlay.is_some_and(|(o, ..)| !o.over_fault()) {
                self.overlay = None;
            }
        }
        self.blocked = blocked;
        if blocked
            || st.update.is_some()
            || st.net == NetUi::Updating
            || self.overlay(now).is_some()
            || self.pairing.is_some()
            || self.identifying(now)
            || self.window_left(now).is_some()
            || st.child_lock
            || self.boot.is_some_and(|t| now.saturating_sub(t) < BOOT_MS)
            || !st.powered
            || st.mode != ModeView::Auto
            || st.brightness == BrightnessView::Off
        {
            self.dismissed = Some(now);
        }
    }

    /// Draw the top layer into `fb` and decide the panel brightness.
    pub fn render(&mut self, now: u64, st: &Status, fb: &mut Framebuffer) -> Frame {
        self.render_for_display(now, st, fb, false).0
    }

    /// The transport can keep the previous logo until the next animation
    /// tick. Resolve every higher-priority layer first. Return true alongside
    /// the frame only while the boot logo itself is visible.
    pub(crate) fn render_for_display(
        &mut self,
        now: u64,
        st: &Status,
        fb: &mut Framebuffer,
        defer_logo: bool,
    ) -> (Frame, bool) {
        self.maintain(now, Some(st));
        let band = self.update_band(st.pm25);
        let updating = st.update.is_some() || st.net == NetUi::Updating;
        let identify = self.identify.phase(now);
        let booting = self
            .boot
            .map(|from| now.saturating_sub(from))
            .filter(|&ms| ms < BOOT_MS);
        let art = self.profile.art;
        let layer = if updating {
            screens::update(fb, st.update.flatten());
            Layer::Update
        } else if let Some(o) = self.overlay(now) {
            draw_overlay(fb, o, self.profile);
            Layer::Overlay
        } else if st.fault.is_some() {
            screens::alert(fb, art.fan, 0, screens::Sign::Alert);
            Layer::Fault
        } else if st.door_open || st.cover_open {
            screens::open(fb, art, !st.door_open);
            Layer::Door
        } else if let Some(p) = self.pairing.as_ref() {
            let left = u32::try_from(p.until_ms.saturating_sub(now).div_ceil(1000)).unwrap_or(0);
            if p.code_page {
                screens::pairing_code(fb, p.manual.as_str(), left);
            } else {
                screens::pairing(fb, &p.qr, p.manual.as_str(), left);
            }
            Layer::Qr
        } else if let Some(ms) = booting {
            if defer_logo && identify.is_none() {
                return (
                    Frame {
                        brightness: Brightness::Bright,
                    },
                    true,
                );
            }
            screens::boot(fb, u32::try_from(ms).unwrap_or(0));
            Layer::Boot
        } else if let Some(page) = &st.air.page
            && self.dismissed.is_none_or(|t| t < st.air.started)
            && now < st.air.until
        {
            screens::sources::draw(fb, page);
            Layer::Main
        } else {
            let caption = st
                .air
                .changed
                .filter(|&when| self.dismissed.is_none_or(|t| t < when))
                .and_then(|when| {
                    let age = now.saturating_sub(when);
                    let left = crate::panel::sources::PAGE_MS.saturating_sub(age);
                    // Fade only the footer. Its three-second interval includes both fades.
                    let gray = 1 + (age.min(left).min(160) * 14 / 160) as u8;
                    (left > 0).then_some((&st.air.caption, gray))
                });
            screens::with_sources(
                fb,
                &MainView {
                    pm25: st.pm25,
                    bar: st.air.bar.or_else(|| air_bar(st, band)),
                    mode: st.mode,
                    net: net_icon(st.net, now),
                    lock: st.child_lock,
                    functions: st.functions,
                    temp: st.temp,
                    temp_unit: st.temp_unit,
                    rh: st.rh,
                    window: self.window_left(now),
                },
                st.air.bound && self.window_left(now).is_none(),
                caption,
            );
            Layer::Main
        };
        let mut brightness = self.brightness(now, st, layer);
        // Identify has a screen of its own, blinking, over all but the ones that ask for
        // attention; it lights the panel even where the setting or Sleep keep it dark.
        if let Some(on) = identify
            && matches!(layer, Layer::Main | Layer::Overlay | Layer::Boot)
        {
            screens::identify(fb);
            brightness = if on {
                Brightness::Bright
            } else {
                Brightness::Off
            };
        }
        if layer != Layer::Qr && brightness != Brightness::Off {
            let i = usize::try_from((now / SHIFT_MS) % 8).unwrap_or(0);
            let (dx, dy) = SHIFTS.get(i).copied().unwrap_or((0, 0));
            gfx::shift(fb, dx, dy);
        }
        (
            Frame { brightness },
            layer == Layer::Boot && identify.is_none(),
        )
    }
}

// Use the panel's concentration scale for PM10, independently of PM2.5
// hysteresis and of the Auto controller's speed curves.
fn air_bar(status: &Status, pm25_band: u8) -> Option<BarView> {
    let (kind, level) = match status.secondary {
        Some(SecondaryReading::Pm10(pm)) => (
            BarKind::Pm10,
            u8::try_from(BAND_EDGES.iter().take_while(|&&edge| pm > edge).count()).unwrap_or(3),
        ),
        Some(SecondaryReading::Coarse(index)) => (
            BarKind::Coarse,
            match index {
                0..=8 => 0,
                9..=24 => 1,
                25..=41 => 2,
                _ => 3,
            },
        ),
        Some(SecondaryReading::Tvoc(index)) => (
            BarKind::Tvoc,
            match index {
                0..=60 => 0,
                61..=300 => 1,
                301..=400 => 2,
                _ => 3,
            },
        ),
        None => (BarKind::Pm25, status.pm25.map(|_| pm25_band)?),
    };
    Some(BarView {
        kind,
        lit: level + 1,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    Update,
    Overlay,
    Fault,
    Door,
    Qr,
    Boot,
    Main,
}
