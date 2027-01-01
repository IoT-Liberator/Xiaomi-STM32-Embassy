//! Hardware inputs share one ordered queue. Timestamp at acquisition, before
//! waiting for space. The display never receives or drops a key transition.
use crate::runtime::shared_bus::SharedBus;
use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use purifier_boards::KeyInputs;
use purifier_ui::panel::Input;

// The IRQ-driven touch task runs independently of the rear button scanner.
// Scanned inputs use the board's mask or the CKS05T status register.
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

static INPUTS: Channel<
    CriticalSectionRawMutex,
    (u64, Sample),
    { purifier_profiles::transport::INPUT_SLOTS },
> = Channel::new();

pub(super) fn start(spawner: Spawner, keys: KeyInputs, touch_bus: Option<&'static SharedBus>) {
    keys.start(Readers { spawner, touch_bus });
}

struct Readers {
    spawner: Spawner,
    touch_bus: Option<&'static SharedBus>,
}

impl purifier_boards::keys::KeyTasks for Readers {
    fn button(&self, pin: embassy_stm32::gpio::Input<'static>) {
        self.spawner
            .spawn(button::button_task(pin).expect("rear button"));
    }
    fn touch(&self, irq: purifier_boards::keys::TouchInput) {
        self.spawner.spawn(
            touch::touch_task(self.touch_bus.expect("declared IRQ touch bus"), irq)
                .expect("touch controller"),
        );
    }
    fn scan(&self, input: purifier_boards::keys::Scanned) {
        self.spawner
            .spawn(scan::sample(input, self.touch_bus).expect("key sampler"));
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
