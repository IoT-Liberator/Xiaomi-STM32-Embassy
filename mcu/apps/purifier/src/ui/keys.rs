//! Hardware inputs share one ordered queue. Timestamp at acquisition, before
//! waiting for space. The display never receives or drops a key transition.
use crate::runtime::shared_bus::SharedBus;
use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use purifier_boards::KeyInputs;
use purifier_ui::panel::Input;

// A dedicated touch interrupt and I2C bus allow an independent rear button
// scan. A shared touch bus or directly wired keys use the board's mask.
mod button;
mod scan;
mod touch;

pub(super) enum Sample {
    Key(Input),
    Byte(u8),
}

impl Sample {
    pub(super) fn decode(
        self,
        decoder: &mut product_inputs::Gestures,
        enabled: bool,
    ) -> Option<Input> {
        match self {
            Self::Key(input) => Some(input),
            Self::Byte(byte) => decoder
                .push(byte, enabled)
                .map(|id| Input::Gesture(Some(id))),
        }
    }
}

static INPUTS: Channel<CriticalSectionRawMutex, (u64, Sample), 32> = Channel::new();

pub(super) fn start(spawner: Spawner, keys: KeyInputs, climate_bus: &'static SharedBus) {
    keys.start(Readers {
        spawner,
        climate_bus,
    });
}

struct Readers {
    spawner: Spawner,
    climate_bus: &'static SharedBus,
}

impl purifier_boards::keys::KeyTasks for Readers {
    fn button(&self, pin: embassy_stm32::gpio::Input<'static>) {
        self.spawner
            .spawn(button::button_task(pin).expect("rear button"));
    }
    fn touch(&self, bus: purifier_boards::Bus, irq: purifier_boards::keys::TouchInput) {
        self.spawner
            .spawn(touch::touch_task(bus, irq).expect("touch controller"));
    }
    fn scan(&self, input: purifier_boards::keys::Scanned) {
        self.spawner
            .spawn(scan::sample(input, self.climate_bus).expect("key sampler"));
    }
}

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
