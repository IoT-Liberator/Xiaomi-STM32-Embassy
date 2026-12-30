//! Hardware inputs share one ordered queue. Timestamp at acquisition, before
//! waiting for space. The display never receives or drops a key transition.
use crate::runtime::shared_bus::SharedBus;
use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use purifier_boards::KeyInputs;
use purifier_ui::panel::Input;

// A dedicated touch interrupt and I2C bus allow an independent rear button
// scan. A shared touch bus or directly wired keys use the board's mask.
#[cfg(hardware = "mb3")]
mod button;
#[cfg(not(hardware = "mb3"))]
mod scan;
#[cfg(hardware = "mb3")]
mod touch;

pub(super) enum Sample {
    Key(Input),
    #[cfg(hardware = "za1")]
    Byte(u8),
}

impl Sample {
    pub(super) fn decode(
        self,
        _decoder: &mut product_inputs::Gestures,
        _enabled: bool,
    ) -> Option<Input> {
        match self {
            Self::Key(input) => Some(input),
            #[cfg(hardware = "za1")]
            Self::Byte(byte) => _decoder
                .push(byte, _enabled)
                .map(|id| Input::Gesture(Some(id))),
        }
    }
}

static INPUTS: Channel<CriticalSectionRawMutex, (u64, Sample), 32> = Channel::new();

pub(super) fn start(spawner: Spawner, keys: KeyInputs, climate_bus: &'static SharedBus) {
    #[cfg(hardware = "mb3")]
    {
        let _ = climate_bus;
        spawner.spawn(button::button_task(keys.button).expect("rear button"));
        spawner.spawn(touch::touch_task(keys.touch_i2c, keys.touch_irq).expect("touch controller"));
    }
    #[cfg(not(hardware = "mb3"))]
    spawner.spawn(scan::sample(keys, climate_bus).expect("key sampler"));
}

#[cfg(hardware = "mb3")]
async fn edge(edge: purifier_ui::Edge<purifier_ui::keys::Key>) {
    INPUTS
        .send((edge.at_ms, Sample::Key(Input::Edge(edge.key, edge.down))))
        .await;
}

/// Wake control without consuming the first sample in a sequence.
pub(crate) async fn ready() {
    INPUTS.ready_to_receive().await;
}

pub(super) fn next() -> Option<(u64, Sample)> {
    INPUTS.try_receive().ok()
}
