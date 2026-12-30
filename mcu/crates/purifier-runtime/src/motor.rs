//! Control-to-motor messages for the OLED interrupt executor. The control task
//! publishes the speed and auxiliary outputs in one word. An interrupt may
//! revoke that request while the next control pass is still assembling it.
//!
//! The physical stop precedes these messages. The EXTI handler gates the timer,
//! MotorLoop checks every door sample and Motor::drive checks once more before
//! the register write. See apps/purifier/src/motor/mod.rs for the full pass.
//! The supervisor shared with polling/motor.rs lives in purifier-core/src/motor.rs.

use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU32, Ordering::Relaxed};
use purifier_core::{Door, Instant, door::DoorFilter, profile::Rpm};
use purifier_profiles::motor::{MotorProfile, OpeningPolicy, RestartPolicy, SwitchedOutputs};

const RPM: u32 = u16::MAX as u32;
const RAIL: u32 = 1 << 16;
const ION: u32 = 1 << 17;
const UV: u32 = 1 << 18;
const UPDATE: u32 = 1 << 19;
// A stop command acknowledges an edge. A confirmed interrupted run needs
// explicit consumption as well, so even a concurrent stop cannot erase it.
const WAIT_FOR_STOP: u32 = 1 << 20;
const CANCELLED: u32 = 1 << 21;

/// One interrupt pass uses the same snapshot before and after the interlocks.
#[derive(Clone, Copy, Default)]
pub struct Command {
    /// None means withdrawn, including a stop enforced by an earlier contact.
    pub speed: Option<Rpm>,
    /// Auxiliary outputs. Treatment must follow actual drive.
    pub outputs: SwitchedOutputs,
    /// The flash receiver needs the clock, supply and treatment stopped.
    pub update: bool,
}

/// Only gestures produced by the local panel have a path to the fault latch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Acknowledgement {
    /// Explicit confirmation of the restart prompt.
    ConfirmedRestart,
    /// A physical power key turned the appliance back on.
    LocalPowerOn,
}

/// Shared mailboxes. The control task cannot drive the motor or clear a
/// hardware latch directly. The motor executor never waits for the control task.
pub struct Requests {
    open: OpeningPolicy,
    restart: RestartPolicy,
    command: AtomicU32,
    // Low byte: current door and lid. High byte: openings since the last take.
    contacts: AtomicU16,
    confirmed: AtomicBool,
    fault: AtomicBool,
    clear: AtomicBool,
}

impl Requests {
    /// No demand at boot. The second rail starts high on boards fitted with one.
    #[must_use]
    pub const fn new(profile: MotorProfile) -> Self {
        Self {
            open: profile.open,
            restart: profile.restart,
            command: AtomicU32::new(RAIL),
            contacts: AtomicU16::new(0),
            confirmed: AtomicBool::new(false),
            fault: AtomicBool::new(false),
            clear: AtomicBool::new(false),
        }
    }

    /// Post a complete decision. Preserve an opening that interrupted its calculation.
    pub fn request(&self, speed: Option<Rpm>, outputs: SwitchedOutputs) {
        let command = u32::from(speed.map_or(0, Rpm::get))
            | (u32::from(outputs.rail) * RAIL)
            | (u32::from(outputs.ionizer) * ION)
            | (u32::from(outputs.uv) * UV);
        let held = if speed.is_some() {
            WAIT_FOR_STOP | CANCELLED
        } else {
            CANCELLED
        };
        self.command
            .update(Relaxed, Relaxed, |old| command | (old & held));
    }

    /// Terminal command before the firmware receiver masks interrupts.
    pub fn stop_for_update(&self) {
        self.command.store(UPDATE, Relaxed);
    }

    /// Sample after recording the current contact state, before deciding drive.
    #[must_use]
    pub fn command(&self) -> Command {
        let word = self.command.load(Relaxed);
        Command {
            speed: if word & (WAIT_FOR_STOP | CANCELLED) == 0 {
                Rpm::new(word as u16)
            } else {
                None
            },
            outputs: SwitchedOutputs {
                rail: word & RAIL != 0,
                ionizer: word & ION != 0,
                uv: word & UV != 0,
            },
            update: word & UPDATE != 0,
        }
    }

    /// A contact is open or has opened since the control task last took
    /// its events. A reader must leave the opening pending for control.
    #[must_use]
    pub fn contact_interrupted(&self) -> bool {
        self.contacts.load(Relaxed) != 0
    }

    /// Take even brief openings once, retaining contacts still open.
    #[must_use]
    pub fn contacts(&self) -> u8 {
        let word = self.contacts.fetch_and(0xff, Relaxed);
        (word | (word >> 8)) as u8
    }

    /// A sustained opening refuses new power requests until qualified closure.
    #[must_use]
    pub fn door_confirmed_open(&self) -> bool {
        self.confirmed.load(Relaxed)
    }

    /// Consume an interrupted run and withdraw the old speed in the same store.
    #[must_use]
    pub fn take_contact_stop(&self) -> bool {
        if self.command.load(Relaxed) & CANCELLED == 0 {
            return false;
        }
        self.command.fetch_and(!(RPM | CANCELLED), Relaxed);
        true
    }

    /// Return true only on an edge, to avoid redundant retained-state writes.
    pub fn latch(&self, latched: bool) -> bool {
        self.fault.swap(latched, Relaxed) != latched
    }

    /// A fault is present and neither contact currently reads open.
    #[must_use]
    pub fn can_restart(&self) -> bool {
        self.fault.load(Relaxed) && self.contacts.load(Relaxed) as u8 == 0
    }

    fn accepts_confirmation(&self) -> bool {
        self.restart == RestartPolicy::Confirmation || self.can_restart()
    }

    /// Request a local acknowledgement. A host power command is never one.
    pub fn acknowledge(&self, gesture: Acknowledgement) {
        if gesture == Acknowledgement::LocalPowerOn && self.restart == RestartPolicy::Confirmation {
            return;
        }
        if self.accepts_confirmation() {
            self.clear.store(true, Relaxed);
        }
    }

    /// Recheck eligibility in the interrupt after sampling the contacts.
    /// MotorLoop clears only a latched fault and still enforces the interlocks.
    #[must_use]
    pub fn take_clear(&self) -> bool {
        self.clear.swap(false, Relaxed) && self.accepts_confirmation()
    }
}

/// An opening inhibits the clock immediately. Confirmation and cancellation
/// are separate one-shot events for the power controller.
pub struct ContactSample {
    /// Current qualified interlock input.
    pub door: Door,
    /// Wake the controller on reaching the open interval.
    pub confirmed: bool,
    /// Persist the cancellation of an interrupted run before the next feed.
    pub cancelled: bool,
}

/// Owned by the interrupt executor. Closure qualification applies to all boards.
pub struct Contacts {
    filter: DoorFilter,
    since: Option<Instant>,
    interrupted_run: bool,
}

impl Contacts {
    /// Start with an unqualified door and no interrupted run.
    #[must_use]
    pub const fn new(filter: DoorFilter) -> Self {
        Self {
            filter,
            since: None,
            interrupted_run: false,
        }
    }

    /// Record the physical bits and revoke demand according to the product
    /// contract. A bouncing contact cannot erase an interrupted run.
    #[must_use]
    pub fn sample(
        &mut self,
        requests: &Requests,
        now: Instant,
        bits: u8,
        running: bool,
    ) -> ContactSample {
        let door = self.filter.sample(now, bits != 0);
        let levels = u16::from(bits);
        requests.contacts.update(Relaxed, Relaxed, |previous| {
            (previous & 0xff00) | (levels << 8) | levels
        });
        let mut sample = ContactSample {
            door,
            confirmed: false,
            cancelled: false,
        };
        match requests.open {
            OpeningPolicy::StopOnEdge => {
                if bits != 0 {
                    requests.command.fetch_or(WAIT_FOR_STOP, Relaxed);
                    sample.cancelled = true;
                }
            }
            OpeningPolicy::ConfirmRunning { after_ms } => {
                if door != Door::Open {
                    self.since = None;
                    if door == Door::Closed {
                        self.interrupted_run = false;
                        requests.confirmed.store(false, Relaxed);
                    }
                    return sample;
                }
                // During stall backoff there is no running clock to interrupt.
                self.interrupted_run |= running;
                let since = *self.since.get_or_insert(now);
                if now.millis_since(since) >= u64::from(after_ms)
                    && !requests.confirmed.swap(true, Relaxed)
                {
                    sample.confirmed = true;
                    if self.interrupted_run {
                        requests.command.fetch_or(CANCELLED, Relaxed);
                        sample.cancelled = true;
                    }
                }
            }
        }
        sample
    }
}
