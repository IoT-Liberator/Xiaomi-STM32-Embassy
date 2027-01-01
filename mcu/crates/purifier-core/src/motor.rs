//! Shared motor loop. No executor, board, logging or atomics here.
//! The interrupt and polling adapters both call `MotorLoop::drive`.
//! Only the interrupt adapter waits for a tick and feeds a dedicated deadline.
//! Its fault handlers and independent timer gate do not depend on this loop running.
//! See apps/purifier/src/motor/interrupt.rs for the interrupt adapter and
//! apps/purifier/src/motor/polled.rs for the polled adapter.
//! Its independent `SysTick` cutoff and watchdog setup are in
//! apps/purifier/src/runtime/cooperative/boot.rs.
pub use crate::motor_params::SpeedLimits;
pub use crate::supervisor::RpmSupervisor;
use crate::{
    Door, Drive, Inputs, Instant, Output, ParamsError, RpmMeter, Standstill, fan::TimerResolution,
    motor_params::timing, profile::Rpm,
};
use core::future::Future;

/// The single owner of normal motor supervision and pulse accounting.
pub struct MotorLoop<A> {
    safety: A,
    rpm: RpmMeter,
    standstill: Standstill,
}
impl<T: TimerResolution> MotorLoop<RpmSupervisor<T>> {
    /// Restore the retained inhibit before the first sample. All purifier
    /// drives require 500 ms without pulses to establish standstill.
    #[must_use]
    pub fn start(mut safety: RpmSupervisor<T>, pulses_per_rev: u32, latched: bool) -> Self {
        if latched {
            safety.latch();
        }
        Self::new(safety, pulses_per_rev, 500)
    }

    /// Current fault, including a latch restored before the first motor sample.
    /// The polling adapter uses it to detect a local acknowledgement.
    #[must_use]
    pub fn latched(&self) -> bool {
        self.safety.latched()
    }
}

impl<A: Safety> MotorLoop<A> {
    /// Create a supervisor using one tach pulse stream for all consumers.
    #[must_use]
    pub const fn new(safety: A, pulses_per_rev: u32, quiet_ms: u32) -> Self {
        Self {
            safety,
            rpm: RpmMeter::new(pulses_per_rev),
            standstill: Standstill::new(quiet_ms),
        }
    }

    /// One synchronous decision. The same pulse stream feeds the tachometer
    /// and stall monitor. An opening or stall takes priority over a new request.
    pub fn drive(&mut self, now: Instant, io: &mut impl MotorStep<A::Speed>) -> Drive<A::Speed> {
        let door = io.door(now);
        let pulses = io.pulses();
        if let Some(value) = self.rpm.add(now.as_millis(), pulses) {
            io.measured(value);
        }
        let inputs = Inputs {
            door,
            tach_pulses: pulses,
        };
        self.safety.request_speed(io.requested());
        if io.take_clear() && self.safety.clear_latch() {
            io.cleared();
        }
        let decision = self.safety.decide(now, inputs);
        let applied = io.apply(door, decision);
        if applied == Drive::Stop && decision.drive != Drive::Stop {
            self.safety.drive_withheld();
        }
        let stopped = self.standstill.step(now, applied != Drive::Stop, pulses);
        io.report(decision, applied, stopped);
        applied
    }

    /// Complete one interrupt pass before feeding its deadline. A polling
    /// caller feeds its separate watchdog only at the end of the entire loop.
    pub fn pass(&mut self, now: Instant, io: &mut impl MotorIo<A::Speed>) {
        self.drive(now, io);
        io.feed();
    }

    /// Arm once on entry, then feed only after a complete pass.
    pub async fn run(mut self, mut io: impl MotorIo<A::Speed>) -> ! {
        io.feed();
        loop {
            let now = io.wait().await;
            self.pass(now, &mut io);
        }
    }
}

/// Nonblocking boundary shared by interrupt and polling adapters.
pub trait MotorStep<S> {
    /// Sample every interlock. Uncertain observations must remain unknown.
    fn door(&mut self, now: Instant) -> Door;
    /// Atomically take all pulses since the last pass.
    fn pulses(&mut self) -> u32;
    /// Report a complete measurement window.
    fn measured(&mut self, rpm: u16);
    /// Read the requested speed, including stop.
    fn requested(&self) -> Option<S>;
    /// Consume a deliberate local request to clear a stall.
    fn take_clear(&mut self) -> bool;
    /// Indicate a successful clear.
    fn cleared(&mut self) {}
    /// Publish interlocks and apply the decision. Return the actual command.
    fn apply(&mut self, door: Door, decision: Output<S>) -> Drive<S>;
    /// Publish standstill, mismatch and changed status before allowing a feed.
    fn report(&mut self, decision: Output<S>, applied: Drive<S>, stopped: bool);
}

/// Independent interrupt executor. The only suspension is waiting for a tick.
pub trait MotorIo<S>: MotorStep<S> {
    /// Wait for a door transition or an independent tick, returning the observation time.
    fn wait(&mut self) -> impl Future<Output = Instant>;
    /// Arm or feed the deadline timer. A missed deadline must take the fault path.
    fn feed(&mut self);
}

/// Positive nominal speeds in revolutions per minute.
pub type RpmLimits = SpeedLimits<Rpm>;

impl RpmLimits {
    /// Validate the same envelope for calibration and supervision.
    ///
    /// # Errors
    /// The stall threshold is outside the drive range or the timings are invalid.
    pub fn validate(&self) -> Result<(), ParamsError> {
        if self.minimum > self.stall_threshold || self.stall_threshold > self.maximum {
            return Err(ParamsError::Frequency);
        }
        self.validate_timing()
    }

    /// Apply the shared stall and retry policy to nominal RPM limits.
    #[must_use]
    pub const fn for_range(minimum: Rpm, maximum: Rpm) -> Self {
        Self {
            minimum,
            maximum,
            stall_threshold: minimum,
            spinup_grace_ms: timing::SPINUP_GRACE_MS,
            stall_window_ms: timing::STALL_WINDOW_MS,
            retry_backoff_ms: timing::RETRY_BACKOFF_MS,
            max_retries: timing::MAX_RETRIES,
            healthy_reset_ms: timing::HEALTHY_RESET_MS,
            min_change_interval_ms: timing::MIN_CHANGE_INTERVAL_MS,
        }
    }
}

/// A typed safety authority. Its speed unit must match the actuator.
pub trait Safety {
    /// Requested and accepted speed unit.
    type Speed: Copy + Eq;
    /// Replace the nominal request. None means stop.
    fn request_speed(&mut self, speed: Option<Self::Speed>);
    /// Acknowledge a deliberate request to clear a latched stall.
    fn clear_latch(&mut self) -> bool;
    /// The actuator kept the clock off despite a run decision. Authorities
    /// without a separate pulse monitor need no adjustment.
    fn drive_withheld(&mut self) {}
    /// Step the safety state machine.
    fn decide(&mut self, now: Instant, inputs: Inputs) -> Output<Self::Speed>;
}
impl<T: TimerResolution> Safety for RpmSupervisor<T> {
    type Speed = Rpm;
    fn drive_withheld(&mut self) {
        RpmSupervisor::drive_withheld(self);
    }
    fn request_speed(&mut self, speed: Option<Rpm>) {
        self.request_rpm(speed);
    }
    fn clear_latch(&mut self) -> bool {
        self.clear_fault()
    }
    fn decide(&mut self, now: Instant, inputs: Inputs) -> Output<Rpm> {
        self.step(now, inputs)
    }
}
