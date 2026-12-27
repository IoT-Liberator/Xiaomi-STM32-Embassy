//! Shared high-priority motor loop. No executor, board, logging or atomics here.
//! The application supplies event waiting, input sampling and synchronous output.
//! Its fault handlers and independent timer gate do not depend on this loop running.
pub use crate::motor_params::SpeedLimits;
use crate::{
    Door, Drive, Inputs, Instant, MotorParams, Output, ParamsError, RpmMeter, Standstill,
    Supervisor, motor_params::timing, profile::Rpm,
};
use core::{future::Future, num::NonZeroU16};

/// The single owner of normal motor supervision and pulse accounting.
pub struct MotorLoop<A> {
    safety: A,
    rpm: RpmMeter,
    standstill: Standstill,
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

    /// One event, including the final feed. No task suspension or independent feed here.
    pub fn pass(&mut self, now: Instant, io: &mut impl MotorIo<A::Speed>) {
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

/// Board/application boundary. The only suspension is waiting for the next event.
pub trait MotorIo<S> {
    /// Wait for a door transition or an independent tick, returning the observation time.
    fn wait(&mut self) -> impl Future<Output = Instant>;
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
    fn cleared(&mut self);
    /// Publish interlocks and apply the decision. Return the actual command.
    fn apply(&mut self, door: Door, decision: Output<S>) -> Drive<S>;
    /// Publish standstill, mismatch and changed status before allowing a feed.
    fn report(&mut self, decision: Output<S>, applied: Drive<S>, stopped: bool);
    /// Arm or feed the deadline timer. A missed deadline must take the fault path.
    fn feed(&mut self);
}

/// Positive nominal speeds in revolutions per minute.
pub type RpmLimits = SpeedLimits<Rpm>;

impl RpmLimits {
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

/// The supervisor and its output share a single unit, including during clamping.
pub struct RpmSupervisor(Supervisor<Rpm>);
impl RpmSupervisor {
    /// Restore a latch remembered across reset. Only local acknowledgement clears it.
    pub fn latch(&mut self) {
        self.0.latch();
    }

    /// Convert a validated 3H calibration to RPM. Overflow disables the motor.
    #[must_use]
    pub fn from_clock(motor: Option<MotorParams>) -> Self {
        let limits = motor.and_then(|m| {
            m.limits()
                .try_map(|hz| Rpm::new(hz.get().checked_mul(Rpm::RPM_PER_HZ)?))
        });
        Self(Supervisor::with_limits(limits))
    }

    /// Construct an RPM-domain supervisor. Absent limits inhibit operation.
    ///
    /// # Errors
    /// The limits break a rule of [`MotorParams::new`].
    pub fn new(limits: Option<RpmLimits>) -> Result<Self, ParamsError> {
        if let Some(v) = limits {
            if v.minimum > v.stall_threshold || v.stall_threshold > v.maximum {
                return Err(ParamsError::Frequency);
            }
            v.validate_timing()?;
        }
        Ok(Self(Supervisor::with_limits(limits)))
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
impl Safety for Supervisor {
    type Speed = NonZeroU16;
    fn drive_withheld(&mut self) {
        Supervisor::drive_withheld(self);
    }
    fn request_speed(&mut self, speed: Option<Self::Speed>) {
        self.request(speed.map_or(0, NonZeroU16::get));
    }
    fn clear_latch(&mut self) -> bool {
        self.clear_fault()
    }
    fn decide(&mut self, now: Instant, inputs: Inputs) -> Output {
        self.step(now, inputs)
    }
}
impl Safety for RpmSupervisor {
    type Speed = Rpm;
    fn drive_withheld(&mut self) {
        self.0.drive_withheld();
    }
    fn request_speed(&mut self, speed: Option<Rpm>) {
        self.0.request_speed_in_unit(speed);
    }
    fn clear_latch(&mut self) -> bool {
        self.0.clear_fault()
    }
    fn decide(&mut self, now: Instant, inputs: Inputs) -> Output<Rpm> {
        self.0.step(now, inputs)
    }
}
