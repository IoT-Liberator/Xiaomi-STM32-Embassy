//! Tachometer, door, lid and key edges on every board. `interrupts.rs` captures
//! the active lines from the selected pin map. The motor task consumes latched
//! openings even if the contact has already closed by the time it runs.
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

#[cfg(feature = "hal")]
use crate::board::wiring;
#[cfg(feature = "hal")]
use embassy_stm32::exti::TriggerEdge;

#[cfg(feature = "hal")]
mod interrupts;
#[cfg(feature = "hal")]
pub(crate) type Line = embassy_stm32::exti::ExtiInput<'static, embassy_stm32::mode::Blocking>;

#[cfg(feature = "hal")]
pub(crate) fn tach_edge() -> TriggerEdge {
    use purifier_profiles::motor::Edge;
    match wiring::MOTOR.tach {
        Edge::Rising => TriggerEdge::Rising,
        Edge::Falling => TriggerEdge::Falling,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Lines {
    pub(crate) fg: u32,
    pub(crate) door: u32,
    pub(crate) lid: u32,
    pub(crate) key: u32,
}

impl Lines {
    fn pending(self, group: u32, snapshot: u32) -> u32 {
        (self.fg | self.door | self.lid | self.key) & group & snapshot
    }
}

#[cfg(feature = "hal")]
pub(crate) static EVENTS: Events = Events::new();

pub(crate) struct Events {
    pulses: AtomicU32,
    contacts: AtomicU8,
    #[cfg(any(test, feature = "ports"))]
    key: AtomicU8,
}

impl Events {
    const fn new() -> Self {
        Self {
            pulses: AtomicU32::new(0),
            contacts: AtomicU8::new(0),
            #[cfg(any(test, feature = "ports"))]
            key: AtomicU8::new(0),
        }
    }

    fn record(&self, lines: Lines, pending: u32) {
        if pending & lines.fg != 0 {
            self.pulses.fetch_add(1, Relaxed);
        }
        let open = u8::from(pending & lines.door != 0) | (u8::from(pending & lines.lid != 0) << 1);
        if open != 0 {
            self.contacts.fetch_or(open, Relaxed);
        }
        #[cfg(any(test, feature = "ports"))]
        if pending & lines.key != 0 {
            self.key.store(1, Relaxed);
        }
    }

    #[cfg(any(test, feature = "ports"))]
    pub(crate) fn pulses(&self) -> u32 {
        self.pulses.load(Relaxed)
    }

    #[cfg(any(test, feature = "mb3"))]
    fn take_pulses(&self) -> u32 {
        self.pulses.swap(0, Relaxed)
    }

    pub(crate) fn inhibited(&self) -> bool {
        self.contacts.load(Relaxed) != 0
    }

    pub(crate) fn contacts(&self, door: bool, lid: bool) -> u8 {
        self.contacts.swap(0, Relaxed) | u8::from(door) | (u8::from(lid) << 1)
    }

    #[cfg(any(test, feature = "ports"))]
    pub(crate) fn keys(&self, down: [bool; 3]) -> u8 {
        self.key.swap(0, Relaxed)
            | u8::from(down[0])
            | (u8::from(down[1]) << 1)
            | (u8::from(down[2]) << 2)
    }
}

/// Door and tachometer pins held by the 3H supervisor task.
#[cfg(feature = "mb3")]
pub struct DoorInput {
    pub(crate) door: Line,
    pub(crate) _tach: Line,
}

#[cfg(feature = "mb3")]
impl DoorInput {
    /// Consume the latched edge and sample the current contact.
    pub fn is_high(&self) -> bool {
        EVENTS.contacts(self.door.is_high(), false) != 0
    }
}

/// Rising edges since the last speed sample.
#[cfg(feature = "mb3")]
pub fn take_pulses() -> u32 {
    EVENTS.take_pulses()
}

#[cfg(feature = "mb3")]
pub(crate) fn inhibited() -> bool {
    // The timer adapter needs a final PB4 sample while DoorInput owns the pin.
    EVENTS.inhibited() || embassy_stm32::pac::GPIOB.idr().read().0 & wiring::LINES.door != 0
}

/// Touch controller event line. Rearm it only when the task can read the controller.
#[cfg(feature = "mb3")]
pub struct TouchInput(pub(crate) Line);

#[cfg(feature = "mb3")]
impl TouchInput {
    /// Wait for a controller notification, including one received during a read.
    pub async fn wait_for_rising_edge(&mut self) {
        self.0.enable_interrupt();
        interrupts::TOUCH.wait().await;
    }
}

#[cfg(test)]
mod tests;
