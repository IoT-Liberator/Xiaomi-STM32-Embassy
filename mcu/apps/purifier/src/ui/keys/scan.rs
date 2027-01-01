//! Sample GPIO keys or the Elite's touch register. The gesture UART
//! is drained in order, even during a slow control pass.
use super::{INPUTS, Sample};
use crate::runtime::shared_bus::SharedBus;
use embassy_time::{Instant, Timer};
use embedded_hal_async::i2c::I2c;
use purifier_boards::keys::{KeySample, Scanned};
use purifier_sensors::bus::Shared;
use purifier_ui::panel::Input;

#[embassy_executor::task]
pub(crate) async fn sample(mut ports: Scanned, bus: Option<&'static SharedBus>) {
    let mut touch = Touch::new(bus);
    loop {
        purifier_boards::retained_state::note_step(purifier_core::boot::step::KEYS);
        while let Some(byte) = ports.gesture_read() {
            INPUTS
                .send((Instant::now().as_millis(), Sample::Byte(byte)))
                .await;
        }
        let mask = sample_keys(&mut ports, &mut touch).await;
        INPUTS
            .send((Instant::now().as_millis(), Sample::Key(Input::Mask(mask))))
            .await;
        Timer::after_millis(purifier_profiles::transport::SCAN_MS).await;
    }
}
/// The touch controller of the Elite, on the bus of its climate sensor. The keys of the other
/// models have lines of their own.
struct Touch {
    keys: product_inputs::EliteTouch,
    bus: Option<&'static SharedBus>,
}

impl Touch {
    const fn new(bus: Option<&'static SharedBus>) -> Self {
        Self {
            keys: product_inputs::EliteTouch::new(),
            bus,
        }
    }
}

/// The keys that are down, or None when that is not known.
async fn sample_keys(ports: &mut Scanned, touch: &mut Touch) -> Option<u8> {
    let asserted = match ports.sample() {
        KeySample::Buttons(mask) => return Some(mask),
        KeySample::TouchInterrupt(active) => active,
    };
    if !touch.keys.due(asserted) {
        return Some(0);
    }
    let mut raw = [0];
    let status = Shared(touch.bus.expect("declared shared touch bus"))
        .write_read(
            const {
                crate::MODEL
                    .product()
                    .board
                    .i2c_address(purifier_profiles::devices::CKS05T)
            }
            .expect("shared touch controller must be declared"),
            &[product_inputs::ELITE_TOUCH_STATUS],
            &mut raw,
        )
        .await
        .ok()
        .map(|()| raw[0]);
    touch.keys.read(status)
}
