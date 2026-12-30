//! Interrupt adapter for MotorLoop::drive on boards with a hardware gate.
//! See polling/motor.rs for the sampled-pin adapter. Both call the supervisor
//! in crates/purifier-core/src/motor.rs. The interrupt mailbox and contact
//! history live in crates/purifier-runtime/src/motor.rs.
//!
//! Follow a request from purifier-runtime/src/cycle.rs through
//! runtime/control.rs and motor/outputs.rs into Requests. MotorPort::door
//! samples the interlocks before MotorPort::requested supplies the RPM.
//! MotorPort::apply records a latch change before the board can drive.
//! boards/purifier-boards/src/resources/motor.rs checks contacts again,
//! then purifier-core/src/fan.rs converts RPM to the timer divider.
//! The gate and pulse registers live in the board's drivers/fan/gated_timer.rs.
//! Trace the upstream sample through sensors/particles.rs and air_control.rs.
//!
//! Opening a contact gates the clock immediately. MotorProfile.open decides
//! whether a brief opening also cancels the run. The higher-priority
//! drivers/deadline.rs timer guards a stalled supervisor. The hardware
//! gate can expire even if interrupts are masked. See the timer setup in
//! boards/purifier-boards/src/drivers/supervisor_timer.rs.
//!
//! Boot restores the latch from boards/purifier-boards/src/boot/retained_state/
//! before the first pass.
//! ui/effects.rs forwards a confirmed restart or an eligible local power
//! action. Requests::take_clear consumes it once. The motor still has
//! to pass its contact and feedback checks.
use crate::status;
use core::sync::atomic::Ordering::Relaxed;
use purifier_boards::{Motor, retained_state};
use purifier_core::{
    Door, Drive, Instant, Output, StallState,
    door::DoorFilter,
    motor::{MotorIo, MotorLoop, MotorStep},
    profile::Rpm,
};
use purifier_profiles::motor::MotorProfile;
use purifier_runtime::motor::{Acknowledgement, Command, Contacts, Requests};

mod outputs;
#[cfg(hardware = "meb1")]
pub(crate) use outputs::stop_for_update;
pub(crate) use outputs::{STANDSTILL, feedback, request};

const PROFILE: MotorProfile = purifier::motor(crate::MODEL);
static REQUESTS: Requests = Requests::new(PROFILE);

pub(crate) fn contacts() -> u8 {
    REQUESTS.contacts()
}

pub(crate) fn contact_interrupted() -> bool {
    REQUESTS.contact_interrupted()
}

pub(crate) fn door_confirmed_open() -> bool {
    REQUESTS.door_confirmed_open()
}

pub(crate) fn take_contact_stop() -> bool {
    REQUESTS.take_contact_stop()
}

pub(crate) fn can_restart() -> bool {
    REQUESTS.can_restart()
}

pub(crate) fn request_fault_clear() {
    REQUESTS.acknowledge(Acknowledgement::ConfirmedRestart);
}

pub(crate) fn local_power_on() {
    REQUESTS.acknowledge(Acknowledgement::LocalPowerOn);
}

struct MotorPort {
    hardware: Motor,
    contacts: Contacts,
    command: Command,
    previous: Option<Output<Rpm>>,
    mismatch_reported: bool,
}

impl MotorIo<Rpm> for MotorPort {
    async fn wait(&mut self) -> Instant {
        self.hardware.wait().await;
        Instant::from_millis(embassy_time::Instant::now().as_millis())
    }

    fn feed(&mut self) {
        if self.hardware.feed(crate::boot::supervisor_deadline_missed) {
            crate::health::note_supervisor_pass();
        }
    }
}

impl MotorStep<Rpm> for MotorPort {
    fn door(&mut self, now: Instant) -> Door {
        let bits = self.hardware.interlocks();
        let running = self
            .previous
            .is_some_and(|out| matches!(out.drive, Drive::Run(_)));
        let sample = self.contacts.sample(&REQUESTS, now, bits, running);
        // A contact already high at boot need not have raised an interrupt.
        if sample.cancelled {
            retained_state::note_contact_stop();
        }
        if sample.confirmed {
            status::wake();
        }
        self.command = REQUESTS.command();
        sample.door
    }

    fn pulses(&mut self) -> u32 {
        self.hardware.pulse_delta()
    }

    fn measured(&mut self, rpm: u16) {
        outputs::measured(rpm);
    }

    fn requested(&self) -> Option<Rpm> {
        self.command.speed
    }

    fn take_clear(&mut self) -> bool {
        REQUESTS.take_clear()
    }

    fn cleared(&mut self) {
        defmt::info!("motor: fault cleared from the panel");
    }

    fn apply(&mut self, door: Door, out: Output<Rpm>) -> Drive<Rpm> {
        status::publish(status::levels(door, out.stall));
        let latched = out.stall == StallState::Latched;
        if REQUESTS.latch(latched) {
            retained_state::note_latch(latched);
        }
        outputs::apply(&mut self.hardware, self.command, door, out.drive)
    }

    fn report(&mut self, out: Output<Rpm>, applied: Drive<Rpm>, stopped: bool) {
        if STANDSTILL.swap(stopped, Relaxed) != stopped {
            status::wake();
        }
        if applied != out.drive && !self.mismatch_reported {
            // A supply can withhold the clock during its normal start interval.
            defmt::info!("motor: clock withheld");
        }
        self.mismatch_reported = applied != out.drive;
        if self.previous != Some(out) {
            let rpm = match out.drive {
                Drive::Stop => 0,
                Drive::Run(rpm) => rpm.get(),
            };
            let stall = match out.stall {
                StallState::Healthy => 0u8,
                StallState::Backoff { .. } => 1,
                StallState::Latched => 2,
            };
            defmt::info!(
                "motor: rpm={} inhibit={} stall={}",
                rpm,
                out.inhibit.bits(),
                stall
            );
            self.previous = Some(out);
        }
    }
}

#[embassy_executor::task]
async fn supervisor_task(hardware: Motor) {
    // Cold-start policy is owned by the retained-state adapter.
    let latched = retained_state::was_latched();
    REQUESTS.latch(latched);
    let supervisor = purifier::supervisor(crate::MODEL);
    let port = MotorPort {
        hardware,
        contacts: Contacts::new(DoorFilter::new(
            purifier_boards::DOOR_CLOSE_STABLE_MS,
            purifier_boards::DOOR_MAX_SAMPLE_GAP_MS,
        )),
        command: Command::default(),
        previous: None,
        mismatch_reported: false,
    };
    MotorLoop::start(supervisor, PROFILE.pulses_per_rev, latched)
        .run(port)
        .await
}

pub(crate) fn start(hardware: Motor) {
    let executor = purifier_boards::start_motor_executor();
    executor.spawn(supervisor_task(hardware).expect("spawn supervisor task"));
}
