//! Product-selected UI, transport and link notifications. The bus stays in the board.
use super::{Effect, HeldKey, Hold, Screen};
use crate::{
    Function, HoldAction, NetUi, Note, Overlay, Profile, Status, Ui,
    art::Art,
    ring::steps_for,
    screens::{BarKind, BrightnessView, Functions, ModeView, TempUnit},
};
use display_core::{Brightness, Framebuffer, Interface, Panel, Window};
use drv_ssd1320::Ssd1320;
use drv_ssd1327::{Ssd1327, Variant};
use link_service::{CommissioningAnswer, HostLink, NetState, QrRequest, Snapshot};
use purifier_core::{Mode, Settings};
use purifier_profiles::Hardware;
use purifier_profiles::wire::Product;

use purifier_profiles::Model;

fn variant(model: Model) -> Option<Variant> {
    match model.hardware() {
        Hardware::Meb1 => Some(Variant::Elite),
        Hardware::Mb5 | Hardware::Vb4 => Some(Variant::Fourth),
        Hardware::Mb3 | Hardware::Za1 => None,
    }
}

/// A short-lived board borrow. Retain the brightness cache in `PanelOutput`
/// across updates, even when the bus belongs to a larger set of peripherals.
struct Connection<'a, I> {
    model: Model,
    brightness: &'a mut Option<Brightness>,
    bus: &'a mut I,
}

impl<I: Interface> Panel for Connection<'_, I> {
    type Error = I::Error;

    async fn initialize(&mut self, frame: &mut Framebuffer) -> Result<(), Self::Error> {
        *self.brightness = None;
        match variant(self.model) {
            Some(panel) => panel.initialize(self.bus).await,
            None => Ssd1320::new(&mut *self.bus).init(frame).await,
        }
    }

    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        match variant(self.model) {
            Some(_) => Ssd1327::new(&mut *self.bus).flush_window(frame, area).await,
            None => Ssd1320::new(&mut *self.bus).flush_window(frame, area).await,
        }
    }

    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        if *self.brightness == Some(level) {
            return Ok(());
        }
        *self.brightness = None;
        match variant(self.model) {
            Some(panel) => panel.set_brightness(self.bus, level).await?,
            None => Ssd1320::new(&mut *self.bus).set_brightness(level).await?,
        }
        *self.brightness = Some(level);
        Ok(())
    }
}

/// Logical panel state. Drawing and transfers run in the display task.
pub struct ProductPanel {
    model: Model,
    ui: Ui,
    preview: Option<Effect>,
    chirp: bool,
    ring: bool,
    greeted: bool,
}

impl ProductPanel {
    /// Select the physical controller, the same mode table used by the fan and
    /// the pictures of the unit.
    #[must_use]
    pub fn new(product: &'static Product, art: &'static Art) -> Self {
        let speeds = product.speeds;
        let bar = if product.model.hardware() == Hardware::Za1 {
            BarKind::Tvoc
        } else if speeds.coarse_limits.is_some() {
            BarKind::Pm10
        } else {
            BarKind::Pm25
        };
        let profile = Profile::new(speeds.manual_rpm.is_some(), bar, art);
        Self {
            model: product.model,
            ui: Ui::with_profile(profile),
            preview: None,
            chirp: false,
            ring: false,
            greeted: false,
        }
    }

    /// Access the UI for boot and product-specific notices.
    pub fn ui(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// Take a single identify chirp. A stopped request cancels any pending tone.
    pub fn take_chirp(&mut self) -> bool {
        core::mem::take(&mut self.chirp)
    }

    /// Show feedback for an effect already applied by the input handler.
    /// No settings are changed here.
    pub fn feedback(&mut self, now_ms: u64, effect: Effect, link: &mut HostLink) {
        if link.update_hold() {
            return;
        }
        let ui = &mut self.ui;
        ui.input(now_ms);
        self.preview = None;
        match effect {
            Effect::LockedTouch => {
                link.report_locked_touch();
                ui.show(Overlay::Note(Note::ChildLock), now_ms);
            }
            Effect::Pairing => {
                if ui.qr_shown(now_ms) {
                    ui.toggle_qr_page();
                } else if link.is_original_host(now_ms) {
                    link.request_restore();
                    ui.show(Overlay::Note(Note::Resetting), now_ms);
                } else if !link.request_commissioning() {
                    ui.show(Overlay::Note(Note::NoControllerSlot), now_ms);
                }
            }
            Effect::FactoryReset => {
                link.request_restore();
                ui.show(Overlay::Note(Note::Resetting), now_ms);
            }
            Effect::NextBrightness
            | Effect::NextMode
            | Effect::FilterLife
            | Effect::Plasma
            | Effect::SetPower(true) => self.preview = Some(effect),
            Effect::ChildLock(true) => ui.show(Overlay::Note(Note::ChildLock), now_ms),
            Effect::ChildLock(false) => ui.show(Overlay::Note(Note::Unlocked), now_ms),
            Effect::RestartFan | Effect::SetPower(false) | Effect::Main => ui.clear(),
        }
    }

    /// Show the ring of a key that is held, or remove it once the key is up. A code on the
    /// screen stays: the hold only turns its page.
    pub fn holding(&mut self, now_ms: u64, hold: Option<Hold>, link: &HostLink) {
        let ui = &mut self.ui;
        match hold {
            Some(hold) if !link.update_hold() && !ui.qr_shown(now_ms) => {
                let mut countdown = None;
                let action = match hold.action {
                    HeldKey::RestartFan => HoldAction::RestartFan,
                    HeldKey::ConfirmRestart => {
                        ui.input(now_ms);
                        ui.show(
                            Overlay::Confirm {
                                action: crate::ConfirmAction::RestartFan,
                                steps: steps_for(hold.elapsed_ms, hold.total_ms),
                            },
                            now_ms,
                        );
                        self.ring = true;
                        return;
                    }
                    HeldKey::Lock(on) => HoldAction::Lock(on),
                    HeldKey::Pairing { unlock } if link.is_original_host(now_ms) => {
                        HoldAction::NetworkReset { unlock }
                    }
                    HeldKey::Pairing { unlock } => HoldAction::Pairing { unlock },
                    HeldKey::FactoryReset { seconds } => {
                        countdown = Some(seconds);
                        HoldAction::FactoryReset
                    }
                };
                let steps = steps_for(hold.elapsed_ms, hold.total_ms);
                let overlay = Overlay::Hold {
                    action,
                    steps,
                    countdown,
                };
                ui.input(now_ms);
                ui.show(overlay, now_ms);
                self.ring = true;
            }
            _ if core::mem::take(&mut self.ring) => {
                if matches!(
                    ui.overlay(now_ms),
                    Some(Overlay::Hold { .. } | Overlay::Confirm { .. })
                ) {
                    ui.clear();
                }
            }
            _ => {}
        }
    }

    /// Apply the link's pending requests and map live state to a display snapshot.
    /// Taking the pairing request first lets host loss cancel identify as well.
    pub fn status_from_link(
        &mut self,
        now_ms: u64,
        link: &mut HostLink,
        settings: Settings,
        snap: &Snapshot,
    ) -> Status {
        let ui = &mut self.ui;
        match link.take_qr() {
            Some(QrRequest::Show(request)) => {
                // The link already used the same encoder to check this request.
                if ui
                    .show_qr(
                        request.payload(),
                        request.manual(),
                        u32::from(request.timeout_s),
                        now_ms,
                    )
                    .is_err()
                {
                    ui.hide_qr();
                }
            }
            Some(QrRequest::Hide) => ui.hide_qr(),
            Some(QrRequest::Window(seconds)) => ui.show_window(u32::from(seconds), now_ms),
            None => {}
        }
        if let Some(seconds) = link.take_identify() {
            self.chirp = seconds > 0 && !link.update_hold();
            ui.identify(u32::from(seconds), now_ms);
        }
        if let Some(CommissioningAnswer::Refused) = link.take_commissioning() {
            ui.show(Overlay::Note(Note::NoControllerSlot), now_ms);
        }
        let mut st = live_status(settings, snap, link, TempUnit::Celsius);
        st.cover_open = link.model_state.grille_open;
        st.functions = Functions {
            ionizer: matches!(self.model.hardware(), Hardware::Mb5 | Hardware::Vb4)
                && link.model_state.ionizer,
            plasma: self.model.hardware() == Hardware::Meb1
                && link.model_state.plasma.runs(settings.mode == Mode::Sleep),
            uv: self.model.hardware() == Hardware::Meb1 && link.model_state.uv,
        };
        st.second = match self.model.hardware() {
            Hardware::Za1 => link.model_state.gas.map(product_level::gas),
            _ => link.model_state.coarse.map(product_level::coarse),
        };
        match self.preview.take() {
            Some(Effect::NextBrightness) => ui.show(Overlay::Brightness(st.brightness), now_ms),
            Some(Effect::NextMode) => ui.show(Overlay::Mode(st.mode), now_ms),
            Some(Effect::Plasma) => {
                let (function, on) = (Function::Plasma, st.functions.plasma);
                ui.show(Overlay::Note(Note::Function { function, on }), now_ms);
            }
            Some(Effect::SetPower(_)) => self.greeted = false,
            Some(Effect::FilterLife) => {
                let note = snap
                    .filter
                    .map_or(Note::FilterUnknown, |f| Note::FilterLife(f.life_pct));
                ui.show(Overlay::Note(note), now_ms);
            }
            _ => {}
        }
        // Power on shows the filter once, as soon as its life is known. Without a reading the
        // main screen follows directly.
        if !st.powered {
            self.greeted = true;
        } else if !self.greeted
            && let Some(filter) = snap.filter
        {
            self.greeted = true;
            if ui.overlay(now_ms).is_none() {
                ui.show(Overlay::Note(Note::FilterLife(filter.life_pct)), now_ms);
            }
        }
        ui.maintain(now_ms, Some(&st));
        st
    }

    /// Hand off a complete logical frame. A newer snapshot can replace a pending one.
    pub fn snapshot(&mut self, status: Status) -> PanelUpdate {
        self.ui.update_band(status.pm25);
        PanelUpdate {
            model: self.model,
            ui: self.ui.clone(),
            status,
        }
    }
}

/// Display task input. Contains no framebuffer or borrow of the link.
pub struct PanelUpdate {
    model: Model,
    ui: Ui,
    status: Status,
}

/// The display task alone owns the framebuffer and transfer history.
pub struct PanelOutput {
    screen: Screen,
    brightness: Option<Brightness>,
}

impl Default for PanelOutput {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelOutput {
    /// Start with the controller and image uninitialised.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            screen: Screen::new(Ui::new()),
            brightness: None,
        }
    }

    /// Render once, borrowing the board's bus until its last transfer completes.
    /// The caller controls the cadence. Unchanged frames and brightness are silent.
    ///
    /// # Errors
    /// The first bus error. A later tick reinitializes the controller.
    pub async fn tick<I: Interface>(
        &mut self,
        now_ms: u64,
        update: PanelUpdate,
        bus: &mut I,
    ) -> Result<(), I::Error> {
        self.screen.ui = update.ui;
        let mut connection = Connection {
            model: update.model,
            brightness: &mut self.brightness,
            bus,
        };
        self.screen
            .tick(
                &mut connection,
                Some(&update.status),
                || now_ms,
                1000,
                |_, _, _| {},
            )
            .await
    }
}

/// Live settings, readings, network and update state shared by all panels.
#[must_use]
pub fn live_status(settings: Settings, snap: &Snapshot, link: &HostLink, unit: TempUnit) -> Status {
    let mut st = status(settings);
    st.matter = link.extended();
    st.net = match link.network() {
        Some(NetState::Unprov) => NetUi::Unprovisioned,
        Some(NetState::Uap) => NetUi::Commissioning,
        Some(NetState::Offline) => NetUi::Connecting,
        Some(NetState::Local) => NetUi::Local,
        Some(NetState::Cloud) => NetUi::Online,
        Some(NetState::Updating) => NetUi::Updating,
        Some(NetState::Stop) | None => NetUi::Unknown,
    };
    st.update = if link.update_hold() {
        Some(None)
    } else if st.net == NetUi::Updating {
        Some(link.update_progress().shown())
    } else {
        None
    };
    st.fault = snap.latched.then_some(1);
    st.door_open = snap.door_open;
    st.pm25 = snap.pm25;
    st.temp_unit = unit;
    st.temp = snap.temp.map(|temp| st.temp_unit.from_tenths_c(temp));
    st.rh = snap.rh.map(|rh| {
        u8::try_from(rh.saturating_add(5) / 10)
            .unwrap_or(100)
            .min(100)
    });
    st
}

/// Project the product settings before adding the latest sensor and host data.
#[must_use]
pub fn status(settings: Settings) -> Status {
    Status {
        powered: settings.power,
        mode: match settings.mode {
            Mode::Auto => ModeView::Auto,
            Mode::Sleep => ModeView::Sleep,
            Mode::Manual => ModeView::Level(settings.fan_level),
            Mode::Favorite => ModeView::Favorite(settings.favorite_level),
        },
        brightness: match settings.brightness {
            0 => BrightnessView::Off,
            1 => BrightnessView::Dim,
            _ => BrightnessView::Bright,
        },
        sound: settings.buzzer,
        child_lock: settings.child_lock,
        temp_unit: TempUnit::Celsius,
        temp: None,
        rh: None,
        pm25: None,
        net: NetUi::Unknown,
        update: None,
        door_open: false,
        cover_open: false,
        functions: Functions::default(),
        second: None,
        fault: None,
        matter: false,
        original: false,
    }
}

/// Levels 0–3 of the bar for the second reading.
mod product_level {
    /// Coarse particles, 1–100: half of the bands Auto uses.
    pub(super) const fn coarse(index: u16) -> u8 {
        match index {
            0..=8 => 0,
            9..=24 => 1,
            25..=41 => 2,
            _ => 3,
        }
    }

    /// Gas reading of Smartmi, the steps of its original display.
    pub(super) const fn gas(tvoc: u16) -> u8 {
        match tvoc {
            0..=60 => 0,
            61..=300 => 1,
            301..=400 => 2,
            _ => 3,
        }
    }
}
