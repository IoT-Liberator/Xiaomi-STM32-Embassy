//! Tachometer, door, lid and key edges on every board. `interrupts.rs` captures
//! the active lines from the selected pin map. The motor task consumes latched
//! openings even if the contact has already closed by the time it runs.
//! The interrupt calls `fan::emergency_stop` on an opening.
//! For reopening the gate after closure see `DoorFilter` in
//! `crates/purifier-core/src/door.rs` and the motor supervisor.
//! `crates/purifier-runtime/src/motor.rs` withdraws a latched request on the
//! four boards that require a fresh command after closure.
//! See `resources/motor.rs` for the final interlock and pulse accounting.
//! The edge and pulses per revolution come from `crates/profiles/src/motor.rs`.
//! `purifier-boards/src/init.rs` enables the edges. Only 4 and 4 Pro have a separate lid input
//! (`board/mb5.rs` and `board/vb4.rs`).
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
    #[cfg(any(test, feature = "polled-io"))]
    key: AtomicU8,
}

impl Events {
    const fn new() -> Self {
        Self {
            pulses: AtomicU32::new(0),
            contacts: AtomicU8::new(0),
            #[cfg(any(test, feature = "polled-io"))]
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
        #[cfg(any(test, feature = "polled-io"))]
        if pending & lines.key != 0 {
            self.key.store(1, Relaxed);
        }
    }

    pub(crate) fn pulses(&self) -> u32 {
        self.pulses.load(Relaxed)
    }

    pub(crate) fn inhibited(&self) -> bool {
        self.contacts.load(Relaxed) != 0
    }

    pub(crate) fn contacts(&self, door: bool, lid: bool) -> u8 {
        self.contacts.swap(0, Relaxed) | u8::from(door) | (u8::from(lid) << 1)
    }

    #[cfg(any(test, feature = "polled-io"))]
    pub(crate) fn keys(&self, down: [bool; 3]) -> u8 {
        self.key.swap(0, Relaxed)
            | u8::from(down[0])
            | (u8::from(down[1]) << 1)
            | (u8::from(down[2]) << 2)
    }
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
