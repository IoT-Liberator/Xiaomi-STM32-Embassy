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
//!    `control::run` publishes `DEMAND_RPM` for the motor task.
//! 3. Supervise. The interrupt task runs `MotorLoop::pass` in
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
//! **Open contacts.** On 3H, `motor/door.rs` can resume after a short pulse.
//! A sustained opening during a run cancels power and `door::requested`
//! rejects the request. The other OLED boards publish speed together with
//! switched outputs via `motor/outputs.rs` and withdraw both on opening.
//!
//! **Deadline.** `drivers/deadline.rs` in the board crate preempts a stalled
//! supervisor. Its sibling `drivers/supervisor_timer.rs` sets up the timer. The
//! hardware gate can stop the clock even with interrupts masked.
//!
//! **Stall recovery.** On the 3H, `MotorPort::report` saves the latch in retained
//! RAM. Other boards record it before sequencing power in `motor/outputs.rs`.
//! In boot/retained_state, ram.rs stores the 3H latch. backup_registers.rs
//! stores it for Elite, 4, 4 Pro and Smartmi.
//! `supervisor_task` restores it before the first motor pass.
//!
//! In crates/ui/src/keys, `panel/release.rs` arms the 3H restart on release.
//! `RESTART_MS` and `CONFIRM_MS` in `mod.rs` set the hold and confirmation times.
//! Only the next Touch press within the window emits `Effect::RestartFan`
//! (`Panel::press` in `panel.rs`). `run_panel` in `ui/panel.rs` sends it to
//! `runtime/control.rs` through `PANEL_EFFECTS`.
//! On 3H, `ui/effects.rs::apply_panel` forwards that gesture. On the other
//! boards `ui/keys.rs::read_panel` accepts RestartFan or a local off-to-on
//! transition when the fault latch is set and all contacts are closed.
//! Both paths call request_fault_clear. MotorLoop::pass in purifier-core
//! consumes the request and rechecks the interlocks before applying drive.
use crate::status;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use purifier_boards::{Motor, retained_state};
use purifier_core::{
    Door, Drive, Instant, Output,
    door::DoorFilter,
    motor::{MotorIo, MotorLoop},
    profile::Rpm,
};

#[cfg(hardware = "mb3")]
use core::sync::atomic::AtomicU16;
#[cfg(hardware = "mb3")]
use embassy_stm32::interrupt;
#[cfg(hardware = "mb3")]
use purifier_core::{MotorParams, StallState, motor::RpmSupervisor};

#[cfg(hardware = "mb3")]
mod door;
#[cfg(not(hardware = "mb3"))]
mod outputs;
#[cfg(hardware = "mb3")]
pub(crate) use door::{door_confirmed_open, take_contact_stop};
#[cfg(hardware = "meb1")]
pub(crate) use outputs::stop_for_update;
#[cfg(not(hardware = "mb3"))]
pub(crate) use outputs::{can_restart, contacts, feedback, request};

const STANDSTILL_QUIET_MS: u32 = 500;
pub(crate) static STANDSTILL: AtomicBool = AtomicBool::new(false);
/// Bit 16 distinguishes a completed window at zero RPM from no reading yet.
pub(crate) static MOTOR_RPM: AtomicU32 = AtomicU32::new(0);
#[cfg(hardware = "mb3")]
pub(crate) static APPLIED_HZ: AtomicU16 = AtomicU16::new(0);
#[cfg(hardware = "mb3")]
/// Read only through door::requested when applying speed to the timer.
pub(crate) static DEMAND_RPM: AtomicU16 = AtomicU16::new(0);

#[cfg(hardware = "mb3")]
#[interrupt]
fn TIM4() {
    purifier_boards::on_deadline_interrupt(crate::boot::fault::supervisor_deadline_missed);
}

#[cfg(hardware = "mb3")]
pub(crate) fn motor_params() -> Option<MotorParams> {
    MotorParams::new(purifier_boards::motor_params()).ok()
}

/// 3H accepts only the panel's confirmed restart gesture. A switched supply
/// additionally requires a latched fault and closed covers at enqueue and
/// consumption. MotorLoop still checks drive interlocks after acknowledgement.
fn local_acknowledgement_allowed() -> bool {
    #[cfg(hardware = "mb3")]
    {
        true
    }
    #[cfg(not(hardware = "mb3"))]
    {
        outputs::can_restart()
    }
}

static CLEAR_FAULT: AtomicBool = AtomicBool::new(false);

/// Queue the local acknowledgement from `ui/effects.rs` (3H) or `ui/keys.rs`.
/// `MotorLoop::pass` in `purifier-core/src/motor.rs` calls `MotorPort::take_clear`
/// to recheck authorization in the interrupt before clearing the latch.
pub(crate) fn request_fault_clear() {
    if local_acknowledgement_allowed() {
        CLEAR_FAULT.store(true, Relaxed);
    }
}

struct MotorPort {
    hardware: Motor,
    filter: DoorFilter,
    #[cfg(not(hardware = "mb3"))]
    outputs: outputs::SwitchedOutputs,
    #[cfg(hardware = "mb3")]
    previous: Option<Output<Rpm>>,
    #[cfg(hardware = "mb3")]
    opening: door::Opening,
    #[cfg(hardware = "mb3")]
    mismatch_reported: bool,
}

fn speed(drive: Drive<Rpm>) -> Option<Rpm> {
    match drive {
        Drive::Run(rpm) => Some(rpm),
        Drive::Stop => None,
    }
}

impl MotorIo<Rpm> for MotorPort {
    async fn wait(&mut self) -> Instant {
        self.hardware.wait().await;
        Instant::from_millis(embassy_time::Instant::now().as_millis())
    }

    fn door(&mut self, now: Instant) -> Door {
        let bits = self.hardware.interlocks();
        let door = self.filter.sample(now, bits != 0);
        #[cfg(hardware = "mb3")]
        self.opening.sample(
            now,
            door,
            self.previous
                .is_some_and(|out| matches!(out.drive, Drive::Run(_))),
        );
        #[cfg(not(hardware = "mb3"))]
        self.outputs.sample(bits);
        door
    }

    fn pulses(&mut self) -> u32 {
        self.hardware.pulse_delta()
    }

    fn measured(&mut self, rpm: u16) {
        MOTOR_RPM.store(u32::from(rpm) | 1 << 16, Relaxed);
    }

    fn requested(&self) -> Option<Rpm> {
        #[cfg(hardware = "mb3")]
        {
            door::requested()
        }
        #[cfg(not(hardware = "mb3"))]
        {
            self.outputs.requested()
        }
    }

    fn take_clear(&mut self) -> bool {
        CLEAR_FAULT.swap(false, Relaxed) && local_acknowledgement_allowed()
    }

    fn cleared(&mut self) {
        #[cfg(hardware = "mb3")]
        defmt::info!("motor: fault cleared from the panel");
    }

    fn apply(&mut self, door: Door, out: Output<Rpm>) -> Drive<Rpm> {
        status::publish(status::levels(door, out.stall));
        let requested = speed(out.drive);
        #[cfg(not(hardware = "mb3"))]
        let requested = self
            .outputs
            .before_drive(&mut self.hardware, door, out.stall, requested);
        let applied = self.hardware.drive(requested);
        #[cfg(hardware = "mb3")]
        APPLIED_HZ.store(speed(applied).map_or(0, Rpm::whole_hz), Relaxed);
        #[cfg(not(hardware = "mb3"))]
        self.outputs.after_drive(&mut self.hardware, speed(applied));
        applied
    }

    fn report(&mut self, out: Output<Rpm>, applied: Drive<Rpm>, stopped: bool) {
        if STANDSTILL.swap(stopped, Relaxed) != stopped {
            status::wake();
        }
        #[cfg(not(hardware = "mb3"))]
        let _ = (out, applied);
        #[cfg(hardware = "mb3")]
        {
            if applied != out.drive && !self.mismatch_reported {
                defmt::error!("motor: requested drive could not be applied");
            }
            self.mismatch_reported = applied != out.drive;
            if self.previous != Some(out) {
                let hz = speed(out.drive).map_or(0, Rpm::whole_hz);
                let stall = match out.stall {
                    StallState::Healthy => 0u8,
                    StallState::Backoff { .. } => 1,
                    StallState::Latched => 2,
                };
                retained_state::note_latch(out.stall == StallState::Latched);
                defmt::info!(
                    "motor: hz={} inhibit={} stall={}",
                    hz,
                    out.inhibit.bits(),
                    stall
                );
                self.previous = Some(out);
            }
        }
    }

    fn feed(&mut self) {
        if self.hardware.feed(
            #[cfg(hardware = "mb3")]
            crate::boot::fault::supervisor_deadline_missed,
        ) {
            crate::health::note_supervisor_pass();
        }
    }
}

#[embassy_executor::task]
async fn supervisor_task(hardware: Motor) {
    #[cfg(hardware = "mb3")]
    let mut supervisor = RpmSupervisor::from_clock(motor_params());
    #[cfg(not(hardware = "mb3"))]
    let mut supervisor = purifier::supervisor(crate::MODEL);
    // On the 3H, the POWER branch in boot/retained_state/ram.rs clears the cold-start record.
    if retained_state::was_latched() {
        supervisor.latch();
        #[cfg(not(hardware = "mb3"))]
        outputs::FAULT.store(true, Relaxed);
    }
    let port = MotorPort {
        hardware,
        filter: DoorFilter::new(
            purifier_boards::DOOR_CLOSE_STABLE_MS,
            purifier_boards::DOOR_MAX_SAMPLE_GAP_MS,
        ),
        #[cfg(not(hardware = "mb3"))]
        outputs: outputs::SwitchedOutputs::default(),
        #[cfg(hardware = "mb3")]
        previous: None,
        #[cfg(hardware = "mb3")]
        opening: door::Opening::default(),
        #[cfg(hardware = "mb3")]
        mismatch_reported: false,
    };
    let pulses = purifier::motor(crate::MODEL).pulses_per_rev;
    MotorLoop::new(supervisor, pulses, STANDSTILL_QUIET_MS)
        .run(port)
        .await
}

pub(crate) fn start(hardware: Motor) {
    let executor = purifier_boards::start_motor_executor();
    executor.spawn(supervisor_task(hardware).expect("spawn supervisor task"));
}
