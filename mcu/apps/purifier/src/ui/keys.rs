//! Buttons, touch and gestures.
use crate::{MODEL, motor, note, runtime::shared_bus::SharedBus};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::{Instant, Timer};
use embedded_hal_async::i2c::I2c;
use product_inputs::Hardware;
use purifier::Appliance;
use purifier_boards::KeyInputs;

use purifier_sensors::bus::Shared;
use purifier_ui::panel::{Controls, ProductPanel};
use purifier_ui::panel::{Effect, Host};

enum Input {
    Gesture(u8),
    Sample(u64, Option<u8>),
}
// Preserve key transitions and byte order even during a slow control pass.
static INPUTS: Channel<CriticalSectionRawMutex, Input, 32> = Channel::new();

/// Apply local input on the control task. Only a deliberate panel action
/// can request a restart. The motor supervisor checks the contacts again.
pub(crate) fn read_panel(
    app: &mut Appliance,
    panel: &mut ProductPanel,
    keys: &mut Controls,
    gestures: &mut product_inputs::Gestures,
    now: u64,
) {
    let enabled = app.link().model_state.gestures && !app.link().update_hold();
    if !enabled {
        *gestures = product_inputs::Gestures::new();
        keys.gesture(false, None, app.controller_mut());
    }
    while let Ok(input) = INPUTS.try_receive() {
        let (now, mask) = match input {
            Input::Gesture(b) => {
                if let Some(id) = gestures.push(b, enabled)
                    && let Some(effect) = keys.gesture(enabled, Some(id), app.controller_mut())
                {
                    panel.feedback(now, effect, app.link_mut());
                }
                continue;
            }
            Input::Sample(at, mask) => (at, mask),
        };
        if !app.link().update_hold() {
            keys.set_fault(motor::can_restart());
            match mask {
                None => keys.unknown(now),
                Some(mask) => {
                    keys.set_host(if app.link().extended() {
                        Host::Extended
                    } else if app.link().is_original_host(now) {
                        Host::Original
                    } else {
                        Host::Unknown
                    });
                    let was_on = app.settings().power;
                    if let Some(effect) = keys.sample(now, mask, app.controller_mut()) {
                        if effect == Effect::RestartFan || (!was_on && app.settings().power) {
                            motor::request_fault_clear();
                        }
                        app.key_pressed();
                        if effect == Effect::FactoryReset {
                            app.factory_reset();
                        }
                        panel.feedback(now, effect, app.link_mut());
                    }
                }
            }
            panel.holding(now, keys.held(now, app.settings()), app.link());
            if keys.take_plasma_toggle() {
                app.toggle_plasma();
            }
        }
    }
}

/// Wake control without consuming the first sample in a sequence.
pub(crate) async fn ready() {
    INPUTS.ready_to_receive().await;
}

#[embassy_executor::task]
pub(crate) async fn sample(mut ports: KeyInputs, bus: &'static SharedBus) {
    let mut touch = Touch::new(bus);
    loop {
        note::step(note::KEYS);
        while let Some(byte) = ports.gesture_read() {
            INPUTS.send(Input::Gesture(byte)).await;
        }
        let mask = sample_keys(&mut ports, &mut touch).await;
        INPUTS
            .send(Input::Sample(Instant::now().as_millis(), mask))
            .await;
        Timer::after_millis(5).await;
    }
}
/// The touch controller of the Elite, on the bus of its climate sensor. The keys of the other
/// models have lines of their own.
struct Touch {
    keys: product_inputs::EliteTouch,
    bus: &'static SharedBus,
}

impl Touch {
    const fn new(bus: &'static SharedBus) -> Self {
        Self {
            keys: product_inputs::EliteTouch::new(),
            bus,
        }
    }
}

/// The keys that are down, or None when that is not known.
async fn sample_keys(ports: &mut KeyInputs, touch: &mut Touch) -> Option<u8> {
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
