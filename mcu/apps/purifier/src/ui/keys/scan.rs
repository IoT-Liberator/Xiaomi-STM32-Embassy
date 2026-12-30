//! Sample GPIO keys or the Elite's touch register. The gesture UART
//! is drained in order, even during a slow control pass.
use super::{INPUTS, Sample};
use crate::{MODEL, runtime::shared_bus::SharedBus};
use embassy_time::{Instant, Timer};
use embedded_hal_async::i2c::I2c;
use product_inputs::Hardware;
use purifier_boards::KeyInputs;
use purifier_sensors::bus::Shared;
use purifier_ui::panel::Input;

#[embassy_executor::task]
pub(crate) async fn sample(mut ports: KeyInputs, bus: &'static SharedBus) {
    let mut touch = Touch::new(bus);
    loop {
        purifier_boards::retained_state::note_step(purifier_core::boot::step::KEYS);
        #[cfg(hardware = "za1")]
        while let Some(byte) = ports.gesture_read() {
            INPUTS
                .send((Instant::now().as_millis(), Sample::Byte(byte)))
                .await;
        }
        let mask = sample_keys(&mut ports, &mut touch).await;
        INPUTS
            .send((Instant::now().as_millis(), Sample::Key(Input::Mask(mask))))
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
