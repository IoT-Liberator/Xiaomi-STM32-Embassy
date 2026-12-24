//! The layer stack: which screen is on top, how bright the panel is, and the timers behind
//! them. Pure logic over a millisecond clock; the firmware calls [`Ui::render`] on a tick and
//! sends the frame when it changed.
//!
//! Order, top first: update, gesture feedback ([`Overlay`]), motor fault, open door, pairing
//! QR, boot logo, main screen. A window opened without a code is no layer: the main screen
//! carries a Matter mark and the time left. A fault or an open door clears the pairing QR for good (it comes
//! back only with a new request) and any feedback that does not belong on those screens.

use crate::Profile;
use display_core::{Brightness, Framebuffer};

use crate::assets as a;
use crate::fmt::Buf;
use crate::gfx;
use crate::qr::{Qr, TooLarge};
use crate::screens::{
    self, BarKind, BrightnessView, Functions, HoldIcon, MainView, ModeView, NetIcon,
};

/// Panel on after a local input when it would otherwise be off (stock: 10 s).
pub const WAKE_MS: u64 = 10_000;
/// Idle time before bright drops to dim.
pub const IDLE_DIM_MS: u64 = 5 * 60_000;
/// Boot logo: a second to brighten and two turns of its ring.
pub const BOOT_MS: u64 = 3_400;
/// Interval of the burn-in shift.
pub const SHIFT_MS: u64 = 2 * 60_000;
/// Longest pairing window (protocol limit).
pub const QR_MAX_S: u32 = 900;
/// Longest identify, seconds (MIIO 91:21).
pub const IDENTIFY_MAX_S: u32 = 600;
/// Identify: the panel is lit for this long, then dark for as long.
pub const IDENTIFY_BLINK_MS: u64 = 500;
/// Safety limit for feedback that the input layer forgets to clear.
pub const HOLD_LIMIT_MS: u64 = 30_000;
/// PM2.5 band edges and their hysteresis, µg/m³.
pub const BAND_EDGES: [u16; 3] = [35, 75, 150];
/// Hysteresis of the band bar.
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

/// Network state as drawn, from MIIO.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NetUi {
    /// No answer yet.
    #[default]
    Unknown,
    /// Not configured.
    Unprovisioned,
    /// Waiting to be configured (icon blinks).
    Commissioning,
    /// Connecting or offline (arcs light up in turn).
    Connecting,
    /// On the network without a controller (gray icon).
    Local,
    /// Connected.
    Online,
    /// Firmware update.
    Updating,
}

/// The device state the screens show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    /// Power.
    pub powered: bool,
    /// Mode.
    pub mode: ModeView,
    /// PM2.5, µg/m³.
    pub pm25: Option<u16>,
    /// Temperature, whole degrees of `temp_unit`.
    pub temp: Option<i16>,
    /// Unit of `temp`.
    pub temp_unit: crate::screens::TempUnit,
    /// Relative humidity, %.
    pub rh: Option<u8>,
    /// Network.
    pub net: NetUi,
    /// Child lock.
    pub child_lock: bool,
    /// Filter door open.
    pub door_open: bool,
    /// Top cover open.
    pub cover_open: bool,
    /// Functions switched on.
    pub functions: Functions,
    /// Level 0–3 of the bar, where it does not show PM2.5.
    pub second: Option<u8>,
    /// Latched motor fault code.
    pub fault: Option<u8>,
    /// Update in progress, with the percentage when known.
    pub update: Option<Option<u8>>,
    /// Brightness setting.
    pub brightness: BrightnessView,
    /// Key sounds on (the back-button sound step names the state it switches to).
    pub sound: bool,
    /// The ESP32 has the MIIO extensions: the Matter steps exist (pairing request, Matter code).
    pub matter: bool,
    /// The ESP32 runs its original firmware: `restore` resets its network.
    pub original: bool,
}

/// Held gestures, as named on the ring screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldAction {
    /// Touch held: power on.
    PowerOn,
    /// Touch held: power off.
    PowerOff,
    /// Back button 3–6 s: the state releasing sets.
    Sound(bool),
    /// Back button 6–10 s (with the MIIO extensions).
    MatterCode,
    /// Both keys 5 s with the MIIO extensions; `unlock` with the child lock on.
    Pairing {
        /// The child lock is on and comes off too.
        unlock: bool,
    },
    /// Both keys 5 s on MIIO.
    NetworkReset {
        /// The child lock is on and comes off too.
        unlock: bool,
    },
    /// Both keys past 5 s.
    FactoryReset,
    /// Child lock on or off.
    Lock(bool),
    /// Door open, back button 5 s.
    ResetFilter,
    /// Fault screen, touch 3 s.
    RestartFan,
}

impl HoldAction {
    /// Name below the ring.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::PowerOn => "Power on",
            Self::PowerOff => "Power off",
            Self::Sound(true) => "Sound on",
            Self::Sound(false) => "Sound off",
            Self::MatterCode => "Matter code",
            Self::Pairing { unlock: false } => "Pairing",
            Self::Pairing { unlock: true } => "Unlock + pairing",
            Self::NetworkReset { unlock: false } => "Network reset",
            Self::NetworkReset { unlock: true } => "Unlock + reset",
            Self::FactoryReset => "Factory reset",
            Self::Lock(true) => "Child lock",
            Self::Lock(false) => "Unlock",
            Self::ResetFilter => "Reset filter",
            Self::RestartFan => "Restart fan",
        }
    }

    fn icon(self, profile: Profile, countdown: Option<u8>) -> HoldIcon {
        let picture = match self {
            Self::PowerOn | Self::PowerOff => &a::POWER,
            Self::Sound(true) => &a::SOUND_ON,
            Self::Sound(false) => &a::SOUND_OFF,
            Self::MatterCode => &a::MATTER_HOLD,
            Self::Pairing { unlock: false } => &a::PAIRING,
            Self::Pairing { unlock: true } => return HoldIcon::Unlock(&a::PAIRING),
            Self::NetworkReset { unlock: false } => &a::NETWORK_RESET,
            Self::NetworkReset { unlock: true } => return HoldIcon::Unlock(&a::NETWORK_RESET),
            Self::FactoryReset => return HoldIcon::Countdown(countdown.unwrap_or(0)),
            Self::Lock(true) => &a::LOCK_HOLD,
            Self::Lock(false) => &a::UNLOCK_HOLD,
            Self::ResetFilter => &a::FILTER_SMALL,
            Self::RestartFan => profile.art.fan_small,
        };
        HoldIcon::Picture(picture)
    }

    /// Whether this feedback stays up over the fault or door screen.
    #[must_use]
    pub const fn over_fault(self) -> bool {
        matches!(
            self,
            Self::FactoryReset | Self::ResetFilter | Self::RestartFan
        )
    }
}

/// New actions that need a tap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    /// Filter life back to 100 %.
    ResetFilter,
    /// Clear the motor fault latch.
    RestartFan,
}

/// Functions with a screen of their own when they are switched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    /// Ionizer.
    Ionizer,
    /// Plasma.
    Plasma,
    /// UV lamp.
    Uv,
}

/// Short screens after an action or a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    /// Released early or not confirmed (1 s).
    Cancelled,
    /// Sound switched (1 s).
    Sound {
        /// New state.
        on: bool,
    },
    /// A function switched (2 s).
    Function {
        /// Which one.
        function: Function,
        /// New state.
        on: bool,
    },
    /// Child lock on, or a touch it refused (2 s).
    ChildLock,
    /// Child lock off (2 s).
    Unlocked,
    /// Refused: no controller slot left (2 s).
    NoControllerSlot,
    /// Factory reset running; stays until the restart.
    Resetting,
    /// Filter life, at power on and after a filter reset (3 s).
    FilterLife(u8),
    /// No filter tag read (3 s).
    FilterUnknown,
}

impl Note {
    const fn duration_ms(self) -> u64 {
        match self {
            Self::Cancelled | Self::Sound { .. } => 1_000,
            Self::ChildLock | Self::Unlocked | Self::Function { .. } | Self::NoControllerSlot => {
                2_000
            }
            Self::FilterLife(_) | Self::FilterUnknown => 3_000,
            Self::Resetting => 60_000,
        }
    }

    const fn over_fault(self) -> bool {
        !matches!(
            self,
            Self::Sound { .. } | Self::Function { .. } | Self::FilterLife(_) | Self::FilterUnknown
        )
    }
}

/// Feedback from the input layer, drawn above everything but the update screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// The new mode after a short touch (2 s after the last one).
    Mode(ModeView),
    /// Brightness after a short press of the back button (2 s).
    Brightness(BrightnessView),
    /// Held gesture with the ring filled to `steps` of [`crate::ring::STEPS`].
    Hold {
        /// Action applied on release.
        action: HoldAction,
        /// Ring fill.
        steps: u16,
        /// Seconds left, shown inside the ring.
        countdown: Option<u8>,
    },
    /// Waiting for the confirming tap.
    Confirm {
        /// What the tap confirms.
        action: ConfirmAction,
        /// Time left, in steps of [`crate::ring::STEPS`].
        steps: u16,
    },
    /// A short message.
    Note(Note),
}

impl Overlay {
    const fn duration_ms(self) -> u64 {
        match self {
            Self::Mode(_) | Self::Brightness(_) => 2_000,
            Self::Hold { .. } | Self::Confirm { .. } => HOLD_LIMIT_MS,
            Self::Note(n) => n.duration_ms(),
        }
    }

    const fn over_fault(self) -> bool {
        match self {
            Self::Mode(_) | Self::Brightness(_) => false,
            Self::Hold { action, .. } => action.over_fault(),
            Self::Confirm { .. } => true,
            Self::Note(n) => n.over_fault(),
        }
    }
}

/// Why a pairing request was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrRefused {
    /// The payload needs a larger QR version than the page has room for.
    TooLarge,
    /// The manual code is not 11 or 21 digits.
    BadCode,
}

impl From<TooLarge> for QrRefused {
    fn from(_: TooLarge) -> Self {
        Self::TooLarge
    }
}

struct Pairing {
    qr: Qr,
    manual: Buf<24>,
    until_ms: u64,
    code_page: bool,
}

/// The screen state.
pub struct Ui {
    profile: Profile,
    /// Feedback, visible from `.1` until `.2`.
    overlay: Option<(Overlay, u64, u64)>,
    pairing: Option<Pairing>,
    window_until: Option<u64>,
    /// Identify blinks the panel from `.0` until `.1`.
    identify: Option<(u64, u64)>,
    boot: Option<u64>,
    awake_until: u64,
    last_input: u64,
    band: u8,
    blocked: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

/// What a render decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// Panel brightness for this frame.
    pub brightness: Brightness,
}

impl Ui {
    /// Nothing shown yet.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_profile(Profile::THREE_H)
    }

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
            identify: None,
            boot: None,
            awake_until: 0,
            last_input: 0,
            band: 0,
            blocked: false,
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

    /// Show the pairing QR and code for `timeout_s` (at most [`QR_MAX_S`]).
    ///
    /// # Errors
    /// [`QrRefused`] when the payload or the code cannot be drawn; nothing changes then.
    pub fn show_qr(
        &mut self,
        payload: &str,
        manual: &str,
        timeout_s: u32,
        now: u64,
    ) -> Result<(), QrRefused> {
        if !matches!(manual.len(), 11 | 21) || !manual.bytes().all(|b| b.is_ascii_digit()) {
            return Err(QrRefused::BadCode);
        }
        let qr = Qr::encode(payload)?;
        self.hide_qr();
        self.pairing = Some(Pairing {
            qr,
            manual: Buf::format(format_args!("{manual}")),
            until_ms: now.saturating_add(u64::from(timeout_s.min(QR_MAX_S)) * 1000),
            code_page: false,
        });
        Ok(())
    }

    /// Mark the main screen with the Matter sign and the time left of a window opened without
    /// a code, for `timeout_s` (at most [`QR_MAX_S`]). Replaces a QR shown.
    pub fn show_window(&mut self, timeout_s: u32, now: u64) {
        self.hide_qr();
        self.window_until = Some(now.saturating_add(u64::from(timeout_s.min(QR_MAX_S)) * 1000));
    }

    /// Blink the panel for `seconds` (at most [`IDENTIFY_MAX_S`]) so that it can be found; 0
    /// stops. A new request restarts the blinking.
    pub fn identify(&mut self, seconds: u32, now: u64) {
        self.identify = (seconds > 0).then(|| {
            let until = now.saturating_add(u64::from(seconds.min(IDENTIFY_MAX_S)) * 1000);
            (now, until)
        });
    }

    /// Whether identify is blinking the panel.
    #[must_use]
    pub fn identifying(&self, now: u64) -> bool {
        self.identify.is_some_and(|(_, until)| now < until)
    }

    /// Seconds left of a window without a code, while it lasts.
    #[must_use]
    pub fn window_left(&self, now: u64) -> Option<u32> {
        self.window_until
            .filter(|&until| now < until)
            .map(|until| u32::try_from(until.saturating_sub(now).div_ceil(1000)).unwrap_or(0))
    }

    /// Hide the QR and wipe the payload and code, and the mark of a window without a code.
    pub fn hide_qr(&mut self) {
        self.wipe_pairing();
        self.window_until = None;
    }

    fn wipe_pairing(&mut self) {
        if let Some(p) = self.pairing.as_mut() {
            p.qr = Qr::blank();
            p.manual = Buf::new();
        }
        self.pairing = None;
    }

    /// Whether the pairing pages are up.
    #[must_use]
    pub fn qr_shown(&self, now: u64) -> bool {
        self.pairing.as_ref().is_some_and(|p| now < p.until_ms)
    }

    /// A tap on the pairing page: switch between the QR and the large code.
    pub fn toggle_qr_page(&mut self) {
        if let Some(p) = self.pairing.as_mut() {
            p.code_page = !p.code_page;
        }
    }

    fn awake(&self, now: u64) -> bool {
        now < self.awake_until
    }

    fn update_band(&mut self, pm: Option<u16>) -> u8 {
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
    }

    /// Draw the top layer into `fb` and decide the panel brightness.
    pub fn render(&mut self, now: u64, st: &Status, fb: &mut Framebuffer) -> Frame {
        self.maintain(now, Some(st));
        let band = self.update_band(st.pm25);
        let updating = st.update.is_some() || st.net == NetUi::Updating;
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
            screens::boot(fb, u32::try_from(ms).unwrap_or(0));
            Layer::Boot
        } else {
            let level = match self.profile.bar {
                BarKind::Pm25 => st.pm25.map(|_| band),
                BarKind::Pm10 | BarKind::Tvoc => st.second,
            };
            screens::main_screen(
                fb,
                &MainView {
                    pm25: st.pm25,
                    bar: self.profile.bar,
                    lit: level.map_or(0, |l| l.min(3) + 1),
                    mode: st.mode,
                    net: net_icon(st.net, now),
                    lock: st.child_lock,
                    functions: st.functions,
                    temp: st.temp,
                    temp_unit: st.temp_unit,
                    rh: st.rh,
                    window: self.window_left(now),
                },
            );
            Layer::Main
        };
        let mut brightness = self.brightness(now, st, layer);
        if !self.identifying(now) {
            self.identify = None;
        }
        // Identify has a screen of its own, blinking, over all but the ones that ask for
        // attention; it lights the panel even where the setting or Sleep keep it dark.
        if let Some((from, _)) = self.identify
            && matches!(layer, Layer::Main | Layer::Overlay | Layer::Boot)
        {
            screens::identify(fb);
            let on = (now.saturating_sub(from) / IDENTIFY_BLINK_MS).is_multiple_of(2);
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
        Frame { brightness }
    }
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

/// The Wi-Fi icon for a network state at time `now` (movement applied).
#[must_use]
pub fn net_icon(net: NetUi, now: u64) -> NetIcon {
    match net {
        NetUi::Unknown | NetUi::Updating => NetIcon::Hidden,
        NetUi::Unprovisioned => NetIcon::Unprovisioned,
        NetUi::Commissioning if now % 1_600 >= 400 => NetIcon::Hidden,
        NetUi::Connecting => NetIcon::Joining(u8::try_from(now / 400 % 4).unwrap_or(0)),
        NetUi::Local => NetIcon::Local,
        NetUi::Commissioning | NetUi::Online => NetIcon::Online,
    }
}

fn draw_overlay(fb: &mut Framebuffer, o: Overlay, profile: Profile) {
    let art = profile.art;
    match o {
        Overlay::Mode(m) => screens::mode(fb, m),
        Overlay::Brightness(b) => screens::brightness(fb, b),
        Overlay::Hold {
            action,
            steps,
            countdown,
        } => screens::hold(fb, action.title(), action.icon(profile, countdown), steps),
        Overlay::Confirm { action, steps } => match action {
            ConfirmAction::ResetFilter => screens::confirm(fb, &a::FILTER, 14, steps),
            ConfirmAction::RestartFan => screens::confirm(fb, art.fan, 0, steps),
        },
        Overlay::Note(n) => match n {
            Note::Cancelled => screens::picture(fb, &a::CANCELLED),
            Note::Sound { on: true } => screens::picture(fb, &a::SPEAKER),
            Note::Sound { on: false } => screens::picture(fb, &a::SPEAKER_OFF),
            Note::Function { function, on } => {
                let pair = match function {
                    Function::Ionizer => art.ion,
                    Function::Plasma => art.plasma,
                    Function::Uv => art.uv,
                };
                match pair {
                    Some([off, lit]) => screens::picture(fb, if on { lit } else { off }),
                    None => fb.clear(0),
                }
            }
            Note::ChildLock => screens::child_lock(fb, true),
            Note::Unlocked => screens::child_lock(fb, false),
            Note::NoControllerSlot => screens::no_slot(fb),
            Note::Resetting => screens::resetting(fb),
            Note::FilterLife(p) => screens::filter_life(fb, p),
            Note::FilterUnknown => screens::filter_unknown(fb),
        },
    }
}
