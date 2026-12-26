//! The second rail, release and air treatment change only in the motor executor.
//! A single atomic word publishes the requested speed together with its outputs.
use crate::{MODEL, health, status};
use core::{
    num::NonZeroU32,
    sync::atomic::{AtomicBool, AtomicU8, AtomicU16, AtomicU32, Ordering::Relaxed},
};
use purifier::{Decision, Feedback};
use purifier_core::{
    Door, Drive, Instant, Output, StallState, door::DoorFilter, motor::MotorIo, profile::Rpm,
};

#[cfg(feature = "meb1")]
static SUPPLY_OFF: embassy_sync::signal::Signal<
    embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex,
    (),
> = embassy_sync::signal::Signal::new();
#[cfg(feature = "meb1")]
const UPDATE: u32 = 1 << 19;

/// The flash receiver masks interrupts. Wait for the motor interrupt to drop
/// the rail and air treatment before handing the board to the receiver.
#[cfg(feature = "meb1")]
pub async fn stop_for_update() {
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
static CLEAR: AtomicBool = AtomicBool::new(false);
static FAULT: AtomicBool = AtomicBool::new(false);
static SPEED: AtomicU16 = AtomicU16::new(0);
static MEASURED: AtomicU32 = AtomicU32::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn request(decision: &Decision) {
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

pub fn contacts() -> u8 {
    OPENED.swap(0, Relaxed) | CONTACTS.load(Relaxed)
}

pub fn feedback() -> Feedback {
    let value = MEASURED.load(Relaxed);
    Feedback {
        applied: Rpm::new(SPEED.load(Relaxed)),
        measured: (value != 0).then_some(value as u16),
        stopped: STOPPED.load(Relaxed),
        supervisor: status::take(),
    }
}

pub fn can_restart() -> bool {
    FAULT.load(Relaxed) && CONTACTS.load(Relaxed) == 0
}

pub fn request_fault_clear() {
    if can_restart() {
        CLEAR.store(true, Relaxed);
    }
}

struct Port {
    hardware: purifier_boards::Motor,
    filter: DoorFilter,
    previous: u32,
    command: u32,
    #[cfg(feature = "meb1")]
    supply: purifier::Supply,
}

impl MotorIo<Rpm> for Port {
    async fn wait(&mut self) -> Instant {
        self.hardware.wait().await;
        Instant::from_millis(embassy_time::Instant::now().as_millis())
    }

    fn door(&mut self, now: Instant) -> Door {
        let bits = self.hardware.interlocks();
        if bits != 0 {
            COMMAND.fetch_or(WAIT_FOR_STOP, Relaxed);
        }
        self.command = COMMAND.load(Relaxed);
        OPENED.fetch_or(bits, Relaxed);
        CONTACTS.store(bits, Relaxed);
        self.filter.sample(now, bits != 0)
    }

    fn pulses(&mut self) -> u32 {
        let total = self.hardware.pulses();
        let delta = total.wrapping_sub(self.previous);
        self.previous = total;
        delta
    }

    fn measured(&mut self, rpm: u16) {
        MEASURED.store(u32::from(rpm) | 1 << 16, Relaxed);
    }

    fn requested(&self) -> Option<Rpm> {
        if self.command & WAIT_FOR_STOP != 0 {
            return None;
        }
        Rpm::new(self.command as u16)
    }
    fn take_clear(&mut self) -> bool {
        CLEAR.swap(false, Relaxed) && can_restart()
    }
    fn cleared(&mut self) {}

    fn apply(&mut self, door: Door, out: Output<Rpm>) -> Drive<Rpm> {
        status::publish(status::levels(door, out.stall));
        let latched = out.stall == StallState::Latched;
        if FAULT.swap(latched, Relaxed) != latched {
            purifier_boards::start::note_latch(latched);
        }
        let speed = match out.drive {
            Drive::Stop => None,
            Drive::Run(v) => Some(v),
        };
        #[cfg(feature = "meb1")]
        let speed = {
            let (rail, release, ready) = self.supply.step(
                embassy_time::Instant::now().as_millis(),
                speed.is_some(),
                door == Door::Open,
            );
            if !rail || !release {
                self.hardware.drive(None);
            }
            self.hardware.motor(rail, release);
            speed.filter(|_| ready)
        };
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        if self.command & RAIL != 0 {
            self.hardware.rail(true);
        }
        let applied = self.hardware.drive(speed);
        let speed = match applied {
            Drive::Run(v) => Some(v),
            Drive::Stop => None,
        };
        #[cfg(any(feature = "mb5", feature = "vb4"))]
        if speed.is_none() && self.command & RAIL == 0 {
            self.hardware.rail(false);
        }
        #[cfg(not(feature = "za1"))]
        self.hardware.air_treatment(
            speed.is_some() && self.command & ION != 0,
            speed.is_some() && self.command & UV != 0,
        );
        #[cfg(feature = "meb1")]
        if self.command & UPDATE != 0 {
            self.hardware.motor(false, false);
            SUPPLY_OFF.signal(());
        }
        SPEED.store(speed.map_or(0, Rpm::get), Relaxed);
        applied
    }

    fn report(&mut self, _: Output<Rpm>, _: Drive<Rpm>, stopped: bool) {
        if STOPPED.swap(stopped, Relaxed) != stopped {
            status::wake();
        }
    }

    fn feed(&mut self) {
        self.hardware.feed();
        health::note_supervisor_pass();
    }
}

#[embassy_executor::task]
pub async fn supervise(hardware: purifier_boards::Motor) {
    let mut safety = purifier::supervisor(MODEL);
    if purifier_boards::start::was_latched() {
        safety.latch();
        FAULT.store(true, Relaxed);
    }
    let port = Port {
        hardware,
        filter: DoorFilter::new(NonZeroU32::new(50).unwrap(), NonZeroU32::new(20).unwrap()),
        previous: 0,
        command: 0,
        #[cfg(feature = "meb1")]
        supply: purifier::Supply::default(),
    };
    super::run(safety, purifier::motor(MODEL).pulses_per_rev, port).await
}
