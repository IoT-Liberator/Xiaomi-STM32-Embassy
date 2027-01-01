//! ProductPanel::input consumes timestamped input and applies controller
//! requests. Controls::sample_with_display in ../keys/panel.rs owns gesture recognition.
//! Each accepted effect reaches the application before the next input.
//! Host requests and readings then produce the latest snapshot. Only
//! screen.rs draws and transfers it.
use super::{Controls, Input};
use crate::keys::Effects;
use crate::{
    Effect, Function, NetUi, Note, Overlay, Profile, SecondaryReading, Status, Ui,
    screens::{BrightnessView, Functions, ModeView, TempUnit},
};
use link_service::{CommissioningAnswer, HostLink, NetState, QrRequest, Snapshot};
use purifier_core::Controller;
use purifier_core::{Mode, Settings};
use purifier_profiles::wire::Product;

/// Logical panel state. Drawing and transfers run in the display task.
pub struct ProductPanel<P = &'static Product> {
    display: Option<DisplayState>,
    chirp: bool,
    keys: Controls<P>,
}

struct DisplayState {
    ui: Ui,
    preview: Option<Effect>,
    greeted: bool,
    presentation: super::Presentation,
}

impl<P: crate::PanelProfile> ProductPanel<P> {
    /// Use the panel artwork and mode table of the selected product.
    #[must_use]
    pub fn new(selector: P) -> Self {
        let profile = Profile::for_display(selector.product());
        Self {
            display: profile.map(|profile| DisplayState {
                ui: Ui::with_profile(profile),
                preview: None,
                greeted: false,
                presentation: super::Presentation::default(),
            }),
            chirp: false,
            keys: Controls::new(selector),
        }
    }

    /// Access presentation on an OLED product.
    ///
    /// # Panics
    ///
    /// Panics if there is no display.
    #[allow(clippy::expect_used)]
    pub fn ui(&mut self) -> &mut Ui {
        &mut self
            .display
            .as_mut()
            .expect("OLED presentation required")
            .ui
    }

    /// Update the display wake timer when this product has a display.
    pub fn local_input(&mut self, now: u64) {
        if let Some(display) = &mut self.display {
            display.ui.input(now);
        }
    }

    /// Whether a presenter was constructed for this product.
    #[must_use]
    pub const fn has_display(&self) -> bool {
        self.display.is_some()
    }

    /// Take a single identify chirp. A stopped request cancels any pending tone.
    pub fn take_chirp(&mut self) -> bool {
        core::mem::take(&mut self.chirp)
    }

    /// Disabling the serial receiver interrupts a sequence of repeated gestures.
    pub fn clear_gestures(&mut self) {
        self.keys.clear_gestures();
    }

    /// Resolve a timestamped input against current settings and contacts.
    /// The caller handles the application effects (tones, reset, restart
    /// and plasma) immediately. Only an accepted action changes settings.
    pub fn input(
        &mut self,
        now: u64,
        input: Input,
        ctl: &mut Controller,
        link: &mut HostLink,
        door_open: bool,
        restart_available: bool,
    ) -> Effects {
        let mut st = status(ctl.settings());
        st.door_open = door_open;
        st.fault = restart_available.then_some(1);
        st.matter = link.extended();
        st.original = link.is_original_host(now);
        if link.update_hold() || link.network() == Some(NetState::Updating) {
            st.update = Some(None);
        }
        let mut accepted = Effects::default();
        for effect in self
            .keys
            .sample_with_display(
                now,
                input,
                &st,
                self.display.as_mut().map(|display| &mut display.ui),
            )
            .iter()
        {
            // purifier-core/src/panel/effect.rs converts power, mode, brightness,
            // lock and sound changes to Controller::apply requests. The accepted
            // list then reaches apps/purifier/src/ui/effects.rs for device I/O.
            if effect.apply(ctl).is_ok() {
                self.feedback(now, effect, link);
                accepted.push(effect);
            }
        }
        accepted
    }

    /// Show feedback for an effect already applied by the input handler.
    /// No settings are changed here.
    pub fn feedback(&mut self, now_ms: u64, effect: Effect, link: &mut HostLink) {
        if link.update_hold() {
            return;
        }
        if matches!(effect, Effect::Chirp | Effect::Beep) {
            return;
        }
        let display = &mut self.display;
        if let Some(display) = display {
            display.preview = None;
        }
        let note = match effect {
            Effect::LockedTouch => {
                link.report_locked_touch();
                None
            }
            Effect::PairingKey
                if display
                    .as_ref()
                    .is_some_and(|display| display.ui.qr_shown(now_ms)) =>
            {
                if let Some(display) = display {
                    display.ui.toggle_qr_page();
                }
                None
            }
            Effect::PairingKey if link.is_original_host(now_ms) => {
                link.request_restore();
                Some(Note::Resetting)
            }
            Effect::PairingKey | Effect::MatterCode | Effect::Pairing { .. } => {
                (!link.request_commissioning()).then_some(Note::NoControllerSlot)
            }
            Effect::NetworkReset { .. } if link.is_original_host(now_ms) => {
                link.request_restore();
                None
            }
            Effect::FactoryReset => {
                link.request_restore();
                Some(Note::Resetting)
            }
            Effect::PreviousMode
            | Effect::FilterLife
            | Effect::ResetFilter
            | Effect::Plasma
            | Effect::SetPower(true) => {
                if let Some(display) = display {
                    display.preview = Some(effect);
                }
                None
            }
            Effect::ChildLock(true) => Some(Note::ChildLock),
            Effect::ChildLock(false) => Some(Note::Unlocked),
            Effect::RestartFan | Effect::SetPower(false) | Effect::Main => {
                if let Some(display) = display {
                    display.ui.clear();
                }
                None
            }
            _ => None,
        };
        if let Some(display) = display
            && let Some(note) = note
        {
            display.ui.show(Overlay::Note(note), now_ms);
        }
    }

    /// Apply the link's pending requests and map live state to a display snapshot.
    /// HostLink queues separate cancellations for pairing and Identify on host loss.
    pub fn status_from_link(
        &mut self,
        now_ms: u64,
        link: &mut HostLink,
        settings: Settings,
        snap: &Snapshot,
    ) -> Status {
        self.service_requests(now_ms, link);
        let unit = if link.model_state.fahrenheit {
            TempUnit::Fahrenheit
        } else {
            TempUnit::Celsius
        };
        let mut st = live_status(settings, snap, link, unit);
        st.original = link.is_original_host(now_ms);
        st.cover_open = link.model_state.grille_open;
        let requested = link.requested_treatment(settings.mode);
        st.functions = Functions {
            ionizer: requested.ionizer,
            plasma: requested.plasma,
            uv: requested.uv,
        };
        let Some(display) = &mut self.display else {
            return st;
        };
        let ui = &mut display.ui;
        match display.preview.take() {
            Some(Effect::PreviousMode) => ui.show(Overlay::Mode(st.mode), now_ms),
            Some(Effect::Plasma) => {
                let (function, on) = (Function::Plasma, st.functions.plasma);
                ui.show(Overlay::Note(Note::Function { function, on }), now_ms);
            }
            Some(Effect::SetPower(_)) => display.greeted = false,
            Some(Effect::FilterLife | Effect::ResetFilter) => {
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
            display.greeted = true;
        } else if !display.greeted
            && let Some(filter) = snap.filter
        {
            display.greeted = true;
            if ui.overlay(now_ms).is_none() {
                ui.show(Overlay::Note(Note::FilterLife(filter.life_pct)), now_ms);
            }
        }
        ui.refresh_filter(snap.filter.map(|reading| reading.life_pct));
        display.presentation.project_link(now_ms, link, &mut st);
        ui.maintain(now_ms, Some(&st));
        st
    }

    /// Consume panel requests and retain Identify audio for the application.
    pub fn service_requests(&mut self, now_ms: u64, link: &mut HostLink) {
        let qr = link.take_qr();
        let identify = link.take_identify();
        let commissioning = link.take_commissioning();
        if let Some(seconds) = identify {
            self.chirp = seconds > 0 && !link.update_hold();
        }
        let Some(display) = &mut self.display else {
            if let Some(sources) = &mut link.air {
                sources.pending_show = None;
            }
            return;
        };
        let ui = &mut display.ui;
        match qr {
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
        if let Some(seconds) = identify {
            ui.identify(u32::from(seconds), now_ms);
        }
        if let Some(CommissioningAnswer::Refused) = commissioning {
            ui.show(Overlay::Note(Note::NoControllerSlot), now_ms);
        }
    }

    /// Hand off a complete logical frame. A newer snapshot can replace a pending one.
    ///
    /// # Panics
    ///
    /// Panics if there is no display.
    pub fn snapshot(&mut self, status: Status) -> PanelUpdate {
        let ui = self.ui();
        ui.update_band(status.pm25);
        PanelUpdate {
            ui: ui.clone(),
            status,
        }
    }
}

/// Display task input. Contains no framebuffer or borrow of the link.
pub struct PanelUpdate {
    pub(super) ui: Ui,
    pub(super) status: Status,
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
    // Show the index that sets the Auto floor even when TVOC is available.
    st.secondary = link
        .model_state
        .coarse
        .filter(|v| (1..=100).contains(v))
        .map(SecondaryReading::Coarse)
        .or_else(|| link.model_state.gas.map(SecondaryReading::Tvoc))
        .or_else(|| snap.display_pm10.map(SecondaryReading::Pm10));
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
        secondary: None,
        fault: None,
        matter: false,
        original: false,
        air: Default::default(),
    }
}
