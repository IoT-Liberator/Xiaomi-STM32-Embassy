//! Buttons, touch and gestures.
use crate::{MODEL, motor, note, runtime::shared_bus::SharedBus};
use embedded_hal_async::i2c::I2c;
use product_inputs::Hardware;
use purifier::Appliance;
use purifier_boards::Ports;
use purifier_sensors::bus::Shared;
use purifier_ui::panel::{Controls, ProductPanel};
use purifier_ui::panel::{Effect, Host};
/// The touch controller of the Elite, on the bus of its climate sensor. The keys of the other
/// models have lines of their own.
pub(crate) struct Touch {
    keys: product_inputs::EliteTouch,
    bus: &'static SharedBus,
}

impl Touch {
    pub(crate) const fn new(bus: &'static SharedBus) -> Self {
        Self {
            keys: product_inputs::EliteTouch::new(),
            bus,
        }
    }
}

/// The keys that are down, or None when that is not known.
async fn sample_keys(ports: &mut Ports, touch: &mut Touch) -> Option<u8> {
    let mask = ports.buttons();
    if MODEL.hardware() != Hardware::Meb1 {
        return Some(mask);
    }
    // The only input of this board is the controller's signal.
    if !touch.keys.due(mask & 1 != 0) {
        return Some(0);
    }
    let mut raw = [0];
    let status = Shared(touch.bus)
        .write_read(
            product_inputs::ELITE_TOUCH_ADDRESS,
            &[product_inputs::ELITE_TOUCH_STATUS],
            &mut raw,
        )
        .await
        .ok()
        .map(|()| raw[0]);
    touch.keys.read(status)
}

pub(crate) async fn read_panel(
    ports: &mut Ports,
    app: &mut Appliance,
    panel: &mut ProductPanel,
    keys: &mut Controls,
    touch: &mut Touch,
    gestures: &mut product_inputs::Gestures,
    now: u64,
) {
    let enabled = app.link.model_state.gestures && !app.link.update_hold();
    if !enabled {
        *gestures = product_inputs::Gestures::new();
        keys.gesture(false, None, &mut app.ctl);
    }
    while let Some(b) = ports.gesture_read() {
        if let Some(id) = gestures.push(b, enabled)
            && let Some(effect) = keys.gesture(enabled, Some(id), &mut app.ctl)
        {
            panel.feedback(now, effect, &mut app.link);
        }
    }
    note::step(note::KEYS);
    if !app.link.update_hold() {
        keys.set_fault(motor::can_restart());
        match sample_keys(ports, touch).await {
            None => keys.unknown(now),
            Some(mask) => {
                keys.set_host(if app.link.extended() {
                    Host::Extended
                } else if app.link.is_original_host(now) {
                    Host::Original
                } else {
                    Host::Unknown
                });
                let was_on = app.ctl.settings().power;
                if let Some(effect) = keys.sample(now, mask, &mut app.ctl) {
                    if effect == Effect::RestartFan || (!was_on && app.ctl.settings().power) {
                        motor::request_fault_clear();
                    }
                    app.key_pressed();
                    if effect == Effect::FactoryReset {
                        app.factory_reset();
                    }
                    panel.feedback(now, effect, &mut app.link);
                }
            }
        }
        panel.holding(now, keys.held(now, app.ctl.settings()), &app.link);
        if keys.take_plasma_toggle() {
            app.toggle_plasma();
        }
    }
}
