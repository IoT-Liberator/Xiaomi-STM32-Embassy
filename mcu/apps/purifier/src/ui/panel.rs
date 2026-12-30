//! The control task owns gestures, presentation and all logical state.
//! keys.rs timestamps each input. ProductPanel::input in
//! crates/ui/src/panel/product.rs calls Controls::sample in keys/panel.rs
//! to recognize gestures, then applies controller requests.
//! effects.rs submits device actions. display.rs receives replaceable pictures.
use super::{display, effects, keys};
use crate::{MODEL, runtime::shared_bus::SharedBus};
use embassy_executor::Spawner;
use embassy_time::Instant;
use link_service::{HostLink, Snapshot};
use purifier::Appliance;
use purifier_boards::Ports;
use purifier_core::Settings;
use purifier_ui::panel::ProductPanel;

/// Twenty pictures per second on every OLED. Key timing never depends on
/// this interval. A slower DMA transfer simply skips an intermediate picture.
const FRAME_MS: u64 = 50;

struct Installed;
impl purifier_ui::PanelProfile for Installed {
    fn product(&self) -> &'static purifier_profiles::wire::Product {
        purifier::product(MODEL)
    }
}

pub(crate) struct Panel {
    state: ProductPanel<Installed>,
    gestures: product_inputs::Gestures,
    next_frame: u64,
    updating: bool,
}

impl Panel {
    pub(crate) fn start(
        spawner: Spawner,
        ports: &mut Ports,
        climate_bus: &'static SharedBus,
    ) -> Self {
        let mut state = ProductPanel::new(Installed);
        state.ui().boot(Instant::now().as_millis());
        spawner.spawn(display::display(ports.take_oled()).expect("OLED transport"));
        keys::start(spawner, ports.take_keys(), climate_bus);
        Self {
            state,
            gestures: product_inputs::Gestures::new(),
            next_frame: 0,
            updating: false,
        }
    }

    pub(crate) fn local_input(&mut self, now: u64) {
        self.state.ui().input(now);
        self.next_frame = now;
    }

    pub(crate) fn consume(&mut self, app: &mut Appliance, now: u64, door_open: bool) {
        let enabled = app.link().model_state.gestures && !app.link().update_hold();
        if !enabled {
            self.gestures = product_inputs::Gestures::new();
            self.state.clear_gestures();
        }
        while let Some((at, sample)) = keys::next() {
            let Some(input) = sample.decode(&mut self.gestures, enabled) else {
                continue;
            };
            let was_on = app.settings().power;
            let (ctl, link) = app.controls();
            let effects =
                self.state
                    .input(at, input, ctl, link, door_open, crate::motor::can_restart());
            for effect in effects.iter() {
                effects::apply(app, effect, was_on);
                self.next_frame = now;
            }
        }
    }

    /// Return a single Identify chirp request, independent of key sound preference.
    pub(crate) fn publish(
        &mut self,
        link: &mut HostLink,
        settings: Settings,
        snap: &Snapshot,
        now: u64,
    ) -> bool {
        if now < self.next_frame && self.updating == link.update_hold() {
            return false;
        }
        self.updating = link.update_hold();
        let status = self.state.status_from_link(now, link, settings, snap);
        display::DISPLAY.signal(self.state.snapshot(status));
        self.next_frame = now.saturating_add(FRAME_MS);
        self.state.take_chirp()
    }
}
