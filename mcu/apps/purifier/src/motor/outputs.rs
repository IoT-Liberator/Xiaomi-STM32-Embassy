//! Publication of buffered motor requests and feedback. The interrupt supervisor in
//! `interrupt.rs` consumes the request, checks interlocks and applies it to the board.
//! The applied setpoint, measured RPM and qualified standstill are reported separately.
use super::REQUESTS;
use crate::status;
use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed};
use purifier::{Decision, Feedback};
use purifier_boards::Motor;
use purifier_core::{Door, Drive, profile::Rpm};
use purifier_profiles::motor::SwitchedOutputs;
use purifier_runtime::motor::Command;

static APPLIED: AtomicU16 = AtomicU16::new(0);
static MEASURED: AtomicU32 = AtomicU32::new(0);
pub(crate) static STANDSTILL: AtomicBool = AtomicBool::new(false);

/// Publish one control pass, preserving any concurrent contact stop.
pub(crate) fn request(decision: &Decision) {
    REQUESTS.request(
        decision.speed,
        SwitchedOutputs {
            rail: decision.outputs.rail,
            ionizer: decision.outputs.ionizer,
            uv: decision.outputs.uv,
        },
    );
}

/// Bit 16 distinguishes a completed window at zero RPM from no reading yet.
pub(super) fn measured(rpm: u16) {
    MEASURED.store(u32::from(rpm) | 1 << 16, Relaxed);
}

/// Keep the interlocks, standstill and both RPM readings from the same
/// completed pass. The deadline interrupt still preempts this short section.
pub(crate) fn feedback() -> Feedback {
    critical_section::with(|_| {
        let value = MEASURED.load(Relaxed);
        Feedback {
            applied: Rpm::new(APPLIED.load(Relaxed)),
            measured: (value != 0).then_some(value as u16),
            stopped: STANDSTILL.load(Relaxed),
            supervisor: status::take(),
        }
    })
}

/// The Elite flash receiver masks interrupts. Wait for the motor interrupt
/// to drop the rail and air treatment before handing the board to the receiver.
#[cfg(update_receiver = "application")]
static SUPPLY_OFF: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();

#[cfg(update_receiver = "application")]
pub(crate) async fn stop_for_update() {
    REQUESTS.stop_for_update();
    SUPPLY_OFF.wait().await;
}

pub(super) fn apply(
    hardware: &mut Motor,
    command: Command,
    door: Door,
    drive: Drive<Rpm>,
) -> Drive<Rpm> {
    let requested = match drive {
        Drive::Run(rpm) => Some(rpm),
        Drive::Stop => None,
    };
    let applied = hardware.apply(requested, door, command.outputs);
    #[cfg(update_receiver = "application")]
    if command.update {
        hardware.disconnect_supply();
        SUPPLY_OFF.signal(());
    }
    let rpm = match applied {
        Drive::Stop => 0,
        Drive::Run(rpm) => rpm.get(),
    };
    APPLIED.store(rpm, Relaxed);
    applied
}
