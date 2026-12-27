//! The second rail, release and air treatment change only in the motor executor.
//! A single atomic word publishes the requested speed together with its outputs.
use super::{MOTOR_RPM, STANDSTILL};
use crate::status;
use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed};
use purifier::{Decision, Feedback};
use purifier_boards::{Motor, retained_state};
use purifier_core::{Door, StallState, profile::Rpm};

#[cfg(hardware = "meb1")]
static SUPPLY_OFF: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
#[cfg(hardware = "meb1")]
const UPDATE: u32 = 1 << 19;

/// The flash receiver masks interrupts. Wait for the motor interrupt to drop
/// the rail and air treatment before handing the board to the receiver.
#[cfg(hardware = "meb1")]
pub(crate) async fn stop_for_update() {
    COMMAND.store(UPDATE, Relaxed);
    SUPPLY_OFF.wait().await;
}

const RAIL: u32 = 1 << 16;
const ION: u32 = 1 << 17;
const UV: u32 = 1 << 18;
// On these four models an opening switches the unit off. A qualified
// closure alone cannot reinstate a command posted before the opening.
const WAIT_FOR_STOP: u32 = 1 << 20;
static COMMAND: AtomicU32 = AtomicU32::new(RAIL);
static CONTACTS: AtomicU8 = AtomicU8::new(0);
static OPENED: AtomicU8 = AtomicU8::new(0);
pub(super) static FAULT: AtomicBool = AtomicBool::new(false);
static SPEED: AtomicU16 = AtomicU16::new(0);

pub(crate) fn request(decision: &Decision) {
    let speed = u32::from(decision.speed.map_or(0, Rpm::get));
    let out = decision.outputs;
    let command = speed
        | (u32::from(out.rail) * RAIL)
        | (u32::from(out.ionizer) * ION)
        | (u32::from(out.uv) * UV);
    if speed == 0 {
        // The control task has withdrawn its previous run request.
        COMMAND.store(command, Relaxed);
    } else {
        // An opening can interrupt the control pass even after it sampled
        // the contacts. Preserve that stop in the same atomic word.
        COMMAND.update(Relaxed, Relaxed, |old| command | (old & WAIT_FOR_STOP));
    }
}

pub(crate) fn contacts() -> u8 {
    OPENED.swap(0, Relaxed) | CONTACTS.load(Relaxed)
}

pub(crate) fn feedback() -> Feedback {
    let value = MOTOR_RPM.load(Relaxed);
    Feedback {
        applied: Rpm::new(SPEED.load(Relaxed)),
        measured: (value != 0).then_some(value as u16),
        stopped: STANDSTILL.load(Relaxed),
        supervisor: status::take(),
    }
}

pub(crate) fn can_restart() -> bool {
    FAULT.load(Relaxed) && CONTACTS.load(Relaxed) == 0
}

#[derive(Default)]
pub(super) struct SwitchedOutputs {
    command: u32,
    #[cfg(hardware = "meb1")]
    supply: purifier::Supply,
}

impl SwitchedOutputs {
    /// Latch an opening before reading the matching speed and supply command.
    pub(super) fn sample(&mut self, bits: u8) {
        if bits != 0 {
            COMMAND.fetch_or(WAIT_FOR_STOP, Relaxed);
        }
        self.command = COMMAND.load(Relaxed);
        OPENED.fetch_or(bits, Relaxed);
        CONTACTS.store(bits, Relaxed);
    }

    pub(super) fn requested(&self) -> Option<Rpm> {
        if self.command & WAIT_FOR_STOP != 0 {
            return None;
        }
        Rpm::new(self.command as u16)
    }

    /// The Elite clock must stop before release or supply goes low.
    pub(super) fn before_drive(
        &mut self,
        hardware: &mut Motor,
        door: Door,
        stall: StallState,
        speed: Option<Rpm>,
    ) -> Option<Rpm> {
        let latched = stall == StallState::Latched;
        if FAULT.swap(latched, Relaxed) != latched {
            retained_state::note_latch(latched);
        }
        #[cfg(not(hardware = "meb1"))]
        let _ = door;
        #[cfg(hardware = "za1")]
        let _ = hardware;
        #[cfg(hardware = "meb1")]
        let speed = {
            let (rail, release, ready) = self.supply.step(
                embassy_time::Instant::now().as_millis(),
                speed.is_some(),
                door == Door::Open,
            );
            if !rail || !release {
                hardware.drive(None);
            }
            hardware.motor(rail, release);
            speed.filter(|_| ready)
        };
        #[cfg(any(hardware = "mb5", hardware = "vb4"))]
        if self.command & RAIL != 0 {
            hardware.rail(true);
        }
        speed
    }

    /// Air treatment follows the actual drive, including a late contact stop.
    pub(super) fn after_drive(&self, hardware: &mut Motor, speed: Option<Rpm>) {
        #[cfg(hardware = "za1")]
        let _ = hardware;
        #[cfg(any(hardware = "mb5", hardware = "vb4"))]
        if speed.is_none() && self.command & RAIL == 0 {
            hardware.rail(false);
        }
        #[cfg(not(hardware = "za1"))]
        hardware.air_treatment(
            speed.is_some() && self.command & ION != 0,
            speed.is_some() && self.command & UV != 0,
        );
        #[cfg(hardware = "meb1")]
        if self.command & UPDATE != 0 {
            hardware.motor(false, false);
            SUPPLY_OFF.signal(());
        }
        SPEED.store(speed.map_or(0, Rpm::get), Relaxed);
    }
}
