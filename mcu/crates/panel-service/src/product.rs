//! Product-selected UI, transport and link notifications. The bus stays in the board.
use crate::{Effect, Screen};
use display_core::{Brightness, Framebuffer, Interface, Panel, Window};
use drv_ssd1320::Ssd1320;
use drv_ssd1327::{Ssd1327, Variant};
use link_service::{Commission, Front, NetState, QrRequest, Snapshot};
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::Product;
use purifier_ui::{
    NetUi, Note, Overlay, Profile, Status, Ui,
    screens::{BrightnessView, ModeView, TempUnit},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Model {
    Elite,
    Fourth,
    Smartmi,
}

impl Model {
    pub(crate) fn for_product(product: &Product) -> Self {
        match product.wire.model {
            "zhimi.airp.meb1" => Self::Elite,
            "zhimi.airpurifier.za1" => Self::Smartmi,
            _ => Self::Fourth,
        }
    }

    fn variant(self) -> Option<Variant> {
        match self {
            Self::Elite => Some(Variant::Elite),
            Self::Fourth => Some(Variant::Fourth),
            Self::Smartmi => None,
        }
    }
}

/// A short-lived board borrow. Retain the brightness cache in ProductPanel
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
        match self.model.variant() {
            Some(panel) => panel.initialize(self.bus).await,
            None => Ssd1320::new(&mut *self.bus).init(frame).await,
        }
    }

    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        match self.model.variant() {
            Some(_) => Ssd1327::new(&mut *self.bus).flush_window(frame, area).await,
            None => Ssd1320::new(&mut *self.bus).flush_window(frame, area).await,
        }
    }

    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        if *self.brightness == Some(level) {
            return Ok(());
        }
        *self.brightness = None;
        match self.model.variant() {
            Some(panel) => panel.set_brightness(self.bus, level).await?,
            None => Ssd1320::new(&mut *self.bus).set_brightness(level).await?,
        }
        *self.brightness = Some(level);
        Ok(())
    }
}

/// Screens and the one framebuffer shared by all updates to a product panel.
pub struct ProductPanel {
    model: Model,
    screen: Screen,
    brightness: Option<Brightness>,
    preview: Option<Effect>,
    chirp: bool,
}

impl ProductPanel {
    /// Select the physical controller and the same mode table used by the fan.
    #[must_use]
    pub fn new(product: &'static Product) -> Self {
        let speeds = product.speeds;
        let profile = Profile::new(speeds.manual_rpm.is_some(), speeds.favorite_rpm.len());
        Self {
            model: Model::for_product(product),
            screen: Screen::new(Ui::with_profile(profile)),
            brightness: None,
            preview: None,
            chirp: false,
        }
    }

    /// Access the UI for boot and product-specific notices.
    pub fn ui(&mut self) -> &mut Ui {
        &mut self.screen.ui
    }

    /// Take a single identify chirp. A stopped request cancels any pending tone.
    pub fn take_chirp(&mut self) -> bool {
        core::mem::take(&mut self.chirp)
    }

    /// Show feedback for an effect already applied by the input handler.
    /// No settings are changed here.
    pub fn feedback(&mut self, now_ms: u64, effect: Effect, link: &mut Front) {
        if link.update_hold() {
            return;
        }
        let ui = &mut self.screen.ui;
        ui.input(now_ms);
        self.preview = None;
        match effect {
            Effect::LockedTouch => {
                link.child_lock_trigger();
                ui.show(Overlay::Note(Note::ChildLock), now_ms);
            }
            Effect::Pairing => {
                if ui.qr_shown(now_ms) {
                    ui.toggle_qr_page();
                } else if !link.request_commissioning() {
                    ui.show(Overlay::Note(Note::NoControllerSlot), now_ms);
                }
            }
            Effect::NextBrightness | Effect::NextMode | Effect::FilterLife => {
                self.preview = Some(effect)
            }
            Effect::SetPower(_) | Effect::Main | Effect::ChildLock(_) => ui.clear(),
            Effect::Plasma => {}
        }
    }

    /// Apply the link's pending requests and map live state to a display snapshot.
    /// Taking the pairing request first lets host loss cancel identify as well.
    pub fn status_from_link(
        &mut self,
        now_ms: u64,
        link: &mut Front,
        settings: Settings,
        snap: &Snapshot,
    ) -> Status {
        let ui = &mut self.screen.ui;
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
        if let Some(Commission::Refused) = link.take_commissioning() {
            ui.show(Overlay::Note(Note::NoControllerSlot), now_ms);
        }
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
        st.temp = snap.temp.map(|temp| st.temp_unit.from_tenths_c(temp));
        st.rh = snap.rh.map(|rh| {
            u8::try_from(rh.saturating_add(5) / 10)
                .unwrap_or(100)
                .min(100)
        });
        match self.preview.take() {
            Some(Effect::NextBrightness) => ui.show(Overlay::Brightness(st.brightness), now_ms),
            Some(Effect::NextMode) => ui.show(Overlay::ModeList(st.mode), now_ms),
            Some(Effect::FilterLife) => {
                let note = snap
                    .filter
                    .map_or(Note::FilterUnknown, |f| Note::FilterLife(f.life_pct));
                ui.show(Overlay::Note(note), now_ms);
            }
            _ => {}
        }
        ui.maintain(now_ms, Some(&st));
        st
    }

    /// Render once, borrowing the board's bus until its last transfer completes.
    /// The caller controls the cadence. Unchanged frames and brightness are silent.
    ///
    /// # Errors
    /// The first bus error. A later tick reinitializes the controller.
    pub async fn tick<I: Interface>(
        &mut self,
        now_ms: u64,
        status: &Status,
        bus: &mut I,
    ) -> Result<(), I::Error> {
        let mut connection = Connection {
            model: self.model,
            brightness: &mut self.brightness,
            bus,
        };
        self.screen
            .tick(&mut connection, Some(status), || now_ms, 1000, |_, _, _| {})
            .await
    }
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
        fault: None,
        matter: false,
    }
}
