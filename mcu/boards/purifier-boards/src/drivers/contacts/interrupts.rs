//! Each EXTI vector acknowledges only its own pending lines. The touch
//! controller must never clear a simultaneous tachometer or door event.
//! The wiring comes from the active schematic included by board/mod.rs.
//! On a door edge the handler cuts the drive here, before the next task poll.
use super::{EVENTS, wiring::LINES};
use embassy_stm32::{interrupt, pac};

use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

pub(super) static TOUCH: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn handle(group: u32) {
    let pending = LINES.pending(group, pac::EXTI.pr(0).read().0);
    if super::wiring::KEY_LINE.rearm_after_read() && pending & LINES.key != 0 {
        pac::EXTI.imr(0).modify(|w| w.0 &= !LINES.key);
    }
    // Write one to clear only the bits from this vector's snapshot.
    pac::EXTI.pr(0).write(|w| w.0 = pending);
    if pending & (LINES.door | LINES.lid) != 0 {
        crate::drivers::fan::emergency_stop();
        // Reset can arrive before the motor task samples this edge.
        if matches!(
            super::wiring::MOTOR.open,
            purifier_profiles::motor::OpeningPolicy::StopOnEdge
        ) {
            crate::retained_state::note_contact_stop();
        }
    }
    EVENTS.record(LINES, pending);
    if super::wiring::KEY_LINE.rearm_after_read() && pending & LINES.key != 0 {
        TOUCH.signal(());
    }
}

#[cfg(contact_exti = "0")]
#[interrupt]
fn EXTI0() {
    handle(1);
}
#[cfg(contact_exti = "1")]
#[interrupt]
fn EXTI1() {
    handle(1 << 1);
}
#[cfg(contact_exti = "2")]
#[interrupt]
fn EXTI2() {
    handle(1 << 2);
}
#[cfg(contact_exti = "3")]
#[interrupt]
fn EXTI3() {
    handle(1 << 3);
}
#[cfg(contact_exti = "4")]
#[interrupt]
fn EXTI4() {
    handle(1 << 4);
}
#[cfg(contact_exti = "9_5")]
#[interrupt]
fn EXTI9_5() {
    handle(0x03e0);
}
#[cfg(contact_exti = "15_10")]
#[interrupt]
fn EXTI15_10() {
    handle(0xfc00);
}
