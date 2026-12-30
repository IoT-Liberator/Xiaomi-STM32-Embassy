//! One motor supervisor for every OLED purifier, started by `runtime/ports.rs`.
//!
//! **3H Auto, from a particle frame to TIM5** (paths relative to mcu/).
//!
//! 1. Sample. In this application, `sensors/particles.rs` publishes
//!    timestamped batches to `Appliance::particle_batch` in `air_control.rs`.
//!    The same file implements `Appliance::control`, called after the drain
//!    in `runtime/control.rs`. `crates/purifier-runtime/src/cycle.rs` holds startup until
//!    settings arrive. Its sibling `curve_run.rs` uses fresh PM2.5 until the
//!    minute mean is ready.
//! 2. Request. In `crates/purifier-core/src`, `demand_ramp.rs` calls
//!    `curve.rs` to interpolate six speeds and advances the command every
//!    100 ms. `CurveRun::step_with_sources` returns RPM. In `runtime/control.rs`,
//!    `control::run` publishes it with `motor::request` in `motor/outputs.rs`.
//! 3. Supervise. The interrupt task calls `MotorLoop::drive` through `pass` in
//!    `crates/purifier-core/src/motor.rs`. It reads `MotorPort::requested`
//!    here, checks contacts and feedback, then calls `MotorPort::apply`.
//!    In `boards/purifier-boards/src/resources/motor.rs`, `Motor::drive`
//!    rechecks the contacts before passing the decision to the fan.
//! 4. Encode. In `crates/purifier-core/src/fan.rs`, `FanDrive::apply` calls
//!    `RpmTimer::divider` for a changed speed. The MB3 profile in
//!    `crates/profiles/src/motor.rs` selects whole Hz. The conversion
//!    `Rpm::whole_hz` lives in `crates/purifier-core/src/profile.rs`.
//!
//!    Example with the reference calibration, default linear curve and
//!    no additional demand. At 75 µg/m³, interpolate between 376 Hz at
//!    55 and 430 Hz at 100. The target is 376 + 54 × 20 / 45 = 400 Hz.
//!    After the ramp settles, 1,600 RPM / 4 gives a command of 400 Hz,
//!    or 140,000 ticks of the 56 MHz timer.
//! 5. Drive. In `boards/purifier-boards/src`, `board/mb3.rs` selects TIM5 CH2.
//!    In `drivers/fan/gated_timer.rs`, `clock_start` writes PSC, ARR and CCR
//!    (0, 139,999 and 70,000 in this example). Feedback via `Motor::pulse_delta`
//!    uses the motor profile's independent tachometer edge and pulses per turn.
//!
//! **Open contacts.** The contact IRQ stops the clock on every opening.
//! `Contacts::sample` in `crates/purifier-runtime/src/motor.rs` then applies
//! `MotorProfile.open`. The 3H can resume after a short pulse, but cancels
//! an interrupted run after a sustained opening. The other four boards
//! withdraw demand immediately, including while waiting for a stall retry.
//!
//! **Deadline.** `drivers/deadline.rs` in the board crate preempts a stalled
//! supervisor. Its sibling `drivers/supervisor_timer.rs` sets up the timer. The
//! hardware gate can stop the clock even with interrupts masked.
//!
//! **Stall recovery.** `MotorPort::apply` records latch changes before drive.
//! In boards/purifier-boards/src/boot/retained_state, ram.rs stores the 3H
//! latch and backup_registers.rs stores it for Elite, 4, 4 Pro and Smartmi.
//! `supervisor_task` restores it before the first motor pass.
//!
//! In crates/ui/src/keys, `panel/release.rs` arms the 3H restart on release.
//! `RESTART_MS` and `CONFIRM_MS` in `mod.rs` set the hold and confirmation times.
//! Only the next Touch press within the window emits `Effect::RestartFan`
//! (`Controls::press_key` in `panel.rs`). The application's `ui/effects.rs`
//! forwards this gesture to `request_fault_clear`.
//! A local off-to-on transition can also acknowledge a stall on the other
//! panels. `Requests::take_clear` checks authorization in the interrupt and
//! MotorLoop enforces the interlocks before permitting a start.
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
