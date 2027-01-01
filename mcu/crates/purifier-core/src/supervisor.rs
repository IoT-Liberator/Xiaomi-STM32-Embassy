//! Motor safety supervisor for all eight board profiles. See `docs/apps/purifier/motor-supervision.md` for the
//! rules and tests. The shared motor loop uses [`crate::motor::RpmSupervisor`].
use crate::{
    ParamsError,
    fan::{RpmTimer, TimerResolution},
    motor::RpmLimits,
    profile::Rpm,
};

/// One flag per supervisor condition: either the current levels,
/// or the conditions that became asserted since the consumer last sampled them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupervisorLevels {
    /// The door is open.
    pub door_open: bool,
    /// A stall retry backoff is active.
    pub stall_backoff: bool,
    /// The motor fault is latched.
    pub latched: bool,
}

/// Monotonic milliseconds since boot.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Instant(u64);
impl Instant {
    /// Construct a timestamp.
    #[must_use]
    pub const fn from_millis(ms: u64) -> Self {
        Self(ms)
    }
    /// Return milliseconds.
    #[must_use]
    pub const fn as_millis(self) -> u64 {
        self.0
    }
    /// Saturating elapsed time.
    #[must_use]
    pub const fn millis_since(self, earlier: Self) -> u64 {
        self.0.saturating_sub(earlier.0)
    }
}
/// Abstract board action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drive<S> {
    /// Abstract safe stop: no clock, with board-defined stop action.
    Stop,
    /// Positive command in the controller’s native unit. The motor loop uses RPM.
    Run(S),
}
/// Door observation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Door {
    /// Known closed.
    Closed,
    /// Open.
    Open,
    /// Not known.
    Unknown,
}
/// Reasons preventing drive.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Inhibit(u8);
impl Inhibit {
    /// No inhibit.
    pub const NONE: Self = Self(0);
    /// Door is not known closed.
    pub const DOOR: Self = Self(1);
    /// Stall retry delay.
    pub const STALL_BACKOFF: Self = Self(2);
    /// Stall latch.
    pub const LATCHED: Self = Self(4);
    /// Missing parameters.
    pub const PARAMS_UNKNOWN: Self = Self(8);
    /// Whether all flags are present.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
    /// Whether no flags are present.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    /// Raw flags.
    #[must_use]
    pub const fn bits(self) -> u8 {
        self.0
    }
    /// Combine flags.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}
/// Visible stall state.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StallState {
    /// No active stall inhibit.
    Healthy,
    /// Retry delay active.
    Backoff {
        /// One-based stall count.
        attempt: u8,
    },
    /// Retry budget exhausted.
    Latched,
}
/// Internal fault state. The retry timer exists only inside `Backoff`, so no timer can
/// release a latch: only `clear_fault` leaves `Latched`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    None,
    Backoff { since: Instant },
    Latched,
}
/// Observations since the previous step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Inputs {
    /// Door state.
    pub door: Door,
    /// Tach pulses counted since the previous step, including zero.
    pub tach_pulses: u32,
}
/// Supervisor decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Output<S> {
    /// Board command.
    pub drive: Drive<S>,
    /// Active inhibits.
    pub inhibit: Inhibit,
    /// Stall status.
    pub stall: StallState,
}
/// Stateful safety authority for one boot.
///
/// All requests pass through this supervisor; unknown parameters inhibit drive.
/// The caller must apply each output and call `step` on door edges and periodically.
pub struct RpmSupervisor<T = RpmTimer> {
    timer: Option<T>,
    params: Option<RpmLimits>,
    request: Option<Rpm>,
    out: Output<Rpm>,
    fault: Fault,
    last_change: Option<Instant>,
    attempts: u8,
    armed_since: Option<Instant>,
    last_pulse: Option<Instant>,
    healthy_since: Option<Instant>,
    pulseless_run_ms: u64,
    previous_step: Option<Instant>,
}
impl<T: TimerResolution> RpmSupervisor<T> {
    /// Apply the timer's physical step while keeping the accepted target in
    /// nominal RPM. Invalid or absent limits inhibit drive.
    #[must_use]
    pub fn for_timer(params: Option<RpmLimits>, timer: T) -> Self {
        let mut supervisor = Self::new(params).unwrap_or_else(|_| Self::with_limits(None));
        supervisor.timer = Some(timer);
        supervisor
    }

    /// Construct a supervisor that distinguishes every nominal RPM.
    ///
    /// # Errors
    /// The limits are unordered or a timing value is invalid.
    pub fn new(params: Option<RpmLimits>) -> Result<Self, ParamsError> {
        if let Some(limits) = params {
            limits.validate()?;
        }
        Ok(Self::with_limits(params))
    }

    const fn with_limits(params: Option<RpmLimits>) -> Self {
        let inhibit = if params.is_some() {
            Inhibit::DOOR
        } else {
            Inhibit::DOOR.union(Inhibit::PARAMS_UNKNOWN)
        };
        Self {
            params,
            timer: None,
            request: None,
            out: Output {
                drive: Drive::Stop,
                inhibit,
                stall: StallState::Healthy,
            },
            fault: Fault::None,
            last_change: None,
            attempts: 0,
            armed_since: None,
            last_pulse: None,
            healthy_since: None,
            pulseless_run_ms: 0,
            previous_step: None,
        }
    }
    pub(crate) fn request_rpm(&mut self, speed: Option<Rpm>) {
        self.request = self
            .params
            .and_then(|limits| speed.map(|value| value.clamp(limits.minimum, limits.maximum)));
    }

    /// Start with the latch of the run before: a restart does not clear it.
    pub fn latch(&mut self) {
        self.fault = Fault::Latched;
    }
    /// The current latch includes a restored fault before the first output.
    pub(crate) fn latched(&self) -> bool {
        self.fault == Fault::Latched
    }
    /// Clear a latch only in response to a deliberate local user action.
    /// Returns true and resets attempts and the pulse-less budget only if latched;
    /// in Healthy and Backoff states returns false without changing anything.
    /// The last output is unchanged until `step`; other inhibits remain effective.
    pub fn clear_fault(&mut self) -> bool {
        if !self.latched() {
            return false;
        }
        self.attempts = 0;
        self.pulseless_run_ms = 0;
        self.fault = Fault::None;
        true
    }
    /// Most recent output.
    #[must_use]
    pub const fn output(&self) -> Output<Rpm> {
        self.out
    }
    /// Number of stalls since the last reset.
    #[must_use]
    pub const fn stall_attempts(&self) -> u8 {
        self.attempts
    }
    /// Advance safety using boot-relative milliseconds and the latest inputs.
    /// Call on every door edge and periodically; apply the returned drive
    /// verbatim. Stops are immediate, while starts and changes are limited.
    /// Backwards time while running records a stall.
    pub fn step(&mut self, now: Instant, inputs: Inputs) -> Output<Rpm> {
        let went_backwards = self.previous_step.is_some_and(|previous| now < previous);
        // Every stored timestamp comes from this clamped clock, so a backwards
        // glitch can neither shorten a backoff nor bypass the rate limit.
        let now = self
            .previous_step
            .map_or(now, |previous| core::cmp::max(previous, now));
        if let Some(params) = self.params
            && !self.supervision_fault(now, went_backwards, params)
        {
            self.pulse_less_budget(now, inputs.tach_pulses, params);
        }
        self.previous_step = Some(now);
        let mut inhibit = self.door_params_gate(inputs.door);
        if let Some(params) = self.params {
            self.expire_backoff(now, params);
            inhibit = inhibit.union(self.stall_inhibit());
            if inhibit.is_empty() && self.request.is_some() {
                self.monitor_stall(now, inputs.tach_pulses, params);
                inhibit = inhibit.union(self.stall_inhibit());
            }
            let target = if inhibit.is_empty() {
                self.request.map_or(Drive::Stop, Drive::Run)
            } else {
                Drive::Stop
            };
            let next = self.rate_limit(now, target, params);
            self.update_monitoring(now, next, params);
            self.out.drive = next;
        } else {
            self.out.drive = Drive::Stop;
        }
        self.out.inhibit = inhibit;
        self.out.stall = self.stall_state();
        self.out
    }

    /// A backwards clock while running or an unsupervised monitored interval is a stall.
    fn supervision_fault(&mut self, now: Instant, went_backwards: bool, params: RpmLimits) -> bool {
        let Some(previous) = self.previous_step else {
            return false;
        };
        let backwards = matches!(self.out.drive, Drive::Run(_)) && went_backwards;
        let gap = matches!(self.out.drive, Drive::Run(speed) if speed >= params.stall_threshold)
            && now.millis_since(previous) >= u64::from(params.stall_window_ms);
        if backwards || gap {
            self.record_stall(now, params);
            true
        } else {
            false
        }
    }

    /// Accumulate monitored run time across stops, recording a stall at the budget.
    fn pulse_less_budget(&mut self, now: Instant, pulses: u32, params: RpmLimits) {
        if self.armed_since.is_none() {
            return;
        }
        if pulses > 0 {
            self.pulseless_run_ms = 0;
        } else if let Some(previous) = self.previous_step {
            self.pulseless_run_ms = self
                .pulseless_run_ms
                .saturating_add(now.millis_since(previous));
        }
        let limit =
            u64::from(params.spinup_grace_ms).saturating_add(u64::from(params.stall_window_ms));
        if self.pulseless_run_ms >= limit {
            self.record_stall(now, params);
        }
    }

    /// Fail closed on an unknown or open door and on absent parameters.
    fn door_params_gate(&self, door: Door) -> Inhibit {
        let mut inhibit = Inhibit::NONE;
        if door != Door::Closed {
            inhibit = inhibit.union(Inhibit::DOOR);
        }
        if self.params.is_none() {
            inhibit = inhibit.union(Inhibit::PARAMS_UNKNOWN);
        }
        inhibit
    }

    /// Keep retry timing independent of door state.
    fn expire_backoff(&mut self, now: Instant, params: RpmLimits) {
        if let Fault::Backoff { since } = self.fault
            && now.millis_since(since) >= u64::from(params.retry_backoff_ms)
        {
            self.fault = Fault::None;
        }
    }

    /// Translate the active fault state into its inhibit bit.
    fn stall_inhibit(&self) -> Inhibit {
        match self.fault {
            Fault::None => Inhibit::NONE,
            Fault::Backoff { .. } => Inhibit::STALL_BACKOFF,
            Fault::Latched => Inhibit::LATCHED,
        }
    }

    /// The fault state as reported to callers.
    fn stall_state(&self) -> StallState {
        match self.fault {
            Fault::None => StallState::Healthy,
            Fault::Backoff { .. } => StallState::Backoff {
                attempt: self.attempts,
            },
            Fault::Latched => StallState::Latched,
        }
    }

    /// Watch the currently applied command, including continuous threshold crossings.
    fn monitor_stall(&mut self, now: Instant, pulses: u32, params: RpmLimits) {
        let Some(start) = self.armed_since else {
            return;
        };
        let grace_end = Instant(start.0.saturating_add(u64::from(params.spinup_grace_ms)));
        if now < grace_end {
            if pulses > 0 {
                self.last_pulse = Some(now);
            }
            return;
        }
        let baseline = self
            .last_pulse
            .map_or(grace_end, |t| core::cmp::max(t, grace_end));
        if now.millis_since(baseline) >= u64::from(params.stall_window_ms) {
            self.record_stall(now, params);
            return;
        }
        if pulses > 0 {
            self.last_pulse = Some(now);
            if self.healthy_since.is_none() {
                self.healthy_since = Some(now);
            }
        }
        if self
            .healthy_since
            .is_some_and(|t| now.millis_since(t) >= u64::from(params.healthy_reset_ms))
        {
            self.attempts = 0;
        }
    }

    /// Count a stall and enter either retry backoff or the persistent latch.
    fn record_stall(&mut self, now: Instant, params: RpmLimits) {
        self.pulseless_run_ms = 0;
        self.attempts = self.attempts.saturating_add(1);
        self.fault = if self.attempts > params.max_retries {
            Fault::Latched
        } else {
            Fault::Backoff { since: now }
        };
    }

    /// Stops bypass the limit; all other output changes observe the last change.
    fn rate_limit(&mut self, now: Instant, target: Drive<Rpm>, params: RpmLimits) -> Drive<Rpm> {
        // Preserve the newest nominal request without moving the timestamp
        // of a physical change. A stop still bypasses the interval.
        if let (Drive::Run(current), Drive::Run(next)) = (self.out.drive, target)
            && self
                .timer
                .as_ref()
                .is_some_and(|timer| timer.equivalent(current, next))
        {
            return target;
        }
        let allowed = self
            .last_change
            .is_none_or(|t| now.millis_since(t) >= u64::from(params.min_change_interval_ms));
        let next = if target == Drive::Stop || target == self.out.drive || allowed {
            target
        } else {
            self.out.drive
        };
        if next != self.out.drive {
            self.last_change = Some(now);
        }
        next
    }

    /// Reset grace and pulse history whenever monitoring starts or stops.
    fn update_monitoring(&mut self, now: Instant, next: Drive<Rpm>, params: RpmLimits) {
        let monitored = matches!(next, Drive::Run(speed) if speed >= params.stall_threshold);
        if !monitored {
            self.drive_withheld();
        } else if self.armed_since.is_none() {
            self.armed_since = Some(now);
            self.last_pulse = None;
            self.healthy_since = None;
        }
    }

    /// The output stage withheld the clock (for example during supply
    /// preparation). Preserve the command for rate limiting, the supervision
    /// deadline and the cumulative time already spent running without pulses.
    pub(crate) fn drive_withheld(&mut self) {
        self.armed_since = None;
        self.last_pulse = None;
        self.healthy_since = None;
    }
}
