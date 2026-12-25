//! Motor safety supervisor; see `docs/SUPERVISOR.md`.
//!
//! `door_params_gate` implements R1–R2; `rate_limit` R3–R5;
//! `monitor_stall`, `record_stall`, `clear_fault`, `expire_backoff`, and `update_monitoring`
//! implement R6–R9; `MotorParams::new` validates R10; saturating time
//! operations implement R8 and R11; `pulse_less_budget` implements R12;
//! `supervision_fault` implements R13–R14.
use core::num::NonZeroU16;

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
pub enum Drive<S = NonZeroU16> {
    /// Abstract safe stop: no clock, with board-defined stop action (R1–R3, R6, R12).
    Stop,
    /// Positive command in the controller’s native unit. On the 3H whole Hz, elsewhere RPM.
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
/// release a latch: only `clear_fault` leaves `Latched` (R6).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Fault {
    None,
    Backoff { since: Instant },
    Latched,
}
/// Unvalidated tuning values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorParamsRaw {
    /// Minimum running frequency in Hz, nonzero and at most the threshold (R4, R10).
    pub min_run_hz: u16,
    /// Maximum permitted frequency in Hz, at least the threshold (R4, R10).
    pub max_hz: u16,
    /// Minimum frequency in Hz for stall monitoring (R6, R9, R10, R12).
    pub stall_threshold_hz: u16,
    /// Per-episode spin-up grace in milliseconds; also part of the cumulative budget (R6, R12).
    pub spinup_grace_ms: u32,
    /// Nonzero no-pulse timeout in milliseconds (R6, R10, R12).
    pub stall_window_ms: u32,
    /// Backoff in milliseconds, at least the minimum change interval (R5, R6, R10).
    pub retry_backoff_ms: u32,
    /// Retries after the first stall; at most 10, zero means immediate latch (R6, R10).
    pub max_retries: u8,
    /// Armed healthy interval in milliseconds required to reset attempts (R7, R10).
    pub healthy_reset_ms: u32,
    /// Minimum interval in milliseconds between changes to Run; at least 500 (R4, R10).
    pub min_change_interval_ms: u32,
}
/// Validated tuning values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorParams(MotorParamsRaw);
/// Invalid parameter rule.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParamsError {
    /// Frequency ordering.
    Frequency,
    /// Zero stall window.
    StallWindow,
    /// Backoff shorter than change interval.
    Backoff,
    /// Change interval below 500ms.
    ChangeInterval,
    /// Healthy interval shorter than window.
    HealthyReset,
    /// Retry count too large.
    MaxRetries,
}
impl MotorParams {
    /// Validate parameters.
    ///
    /// # Errors
    /// Returns the first violated parameter rule.
    pub const fn new(r: MotorParamsRaw) -> Result<Self, ParamsError> {
        if r.min_run_hz == 0
            || r.min_run_hz > r.stall_threshold_hz
            || r.stall_threshold_hz > r.max_hz
        {
            return Err(ParamsError::Frequency);
        }
        if r.stall_window_ms == 0 {
            return Err(ParamsError::StallWindow);
        }
        if r.min_change_interval_ms < 500 {
            return Err(ParamsError::ChangeInterval);
        }
        if r.retry_backoff_ms < r.min_change_interval_ms {
            return Err(ParamsError::Backoff);
        }
        if r.healthy_reset_ms < r.stall_window_ms {
            return Err(ParamsError::HealthyReset);
        }
        if r.max_retries > 10 {
            return Err(ParamsError::MaxRetries);
        }
        Ok(Self(r))
    }
    /// Minimum running command.
    #[must_use]
    pub const fn min_run_hz(self) -> u16 {
        self.0.min_run_hz
    }
    /// Maximum command.
    #[must_use]
    pub const fn max_hz(self) -> u16 {
        self.0.max_hz
    }
    /// Stall detection threshold.
    #[must_use]
    pub const fn stall_threshold_hz(self) -> u16 {
        self.0.stall_threshold_hz
    }
    /// Spin-up grace.
    #[must_use]
    pub const fn spinup_grace_ms(self) -> u32 {
        self.0.spinup_grace_ms
    }
    /// Stall window.
    #[must_use]
    pub const fn stall_window_ms(self) -> u32 {
        self.0.stall_window_ms
    }
    /// Retry backoff.
    #[must_use]
    pub const fn retry_backoff_ms(self) -> u32 {
        self.0.retry_backoff_ms
    }
    /// Retry budget.
    #[must_use]
    pub const fn max_retries(self) -> u8 {
        self.0.max_retries
    }
    /// Healthy reset duration.
    #[must_use]
    pub const fn healthy_reset_ms(self) -> u32 {
        self.0.healthy_reset_ms
    }
    /// Minimum change interval.
    #[must_use]
    pub const fn min_change_interval_ms(self) -> u32 {
        self.0.min_change_interval_ms
    }
}
/// Observations since the previous step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Inputs {
    /// Door state.
    pub door: Door,
    /// Tach pulses counted since the previous step, including zero (R6, R12).
    pub tach_pulses: u32,
}
/// Supervisor decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Output<S = NonZeroU16> {
    /// Board command.
    pub drive: Drive<S>,
    /// Active inhibits.
    pub inhibit: Inhibit,
    /// Stall status.
    pub stall: StallState,
}
/// Stateful safety authority for one boot (R1–R14).
///
/// All requests pass through this supervisor; unknown parameters inhibit drive.
/// The caller must apply each output and call `step` on door edges and periodically.
pub struct Supervisor {
    params: Option<MotorParams>,
    request: u16,
    out: Output,
    fault: Fault,
    last_change: Option<Instant>,
    attempts: u8,
    armed_since: Option<Instant>,
    last_pulse: Option<Instant>,
    healthy_since: Option<Instant>,
    pulseless_run_ms: u64,
    previous_step: Option<Instant>,
}
impl Supervisor {
    /// Construct with validated parameters, or fail closed when absent.
    #[must_use]
    pub const fn new(params: Option<MotorParams>) -> Self {
        let inhibit = if params.is_some() {
            Inhibit::DOOR
        } else {
            Inhibit::DOOR.union(Inhibit::PARAMS_UNKNOWN)
        };
        Self {
            params,
            request: 0,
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
    /// Store the latest requested frequency in Hz; zero requests a stop.
    /// Nonzero values are clamped to the configured range; application occurs
    /// only in `step`, subject to safety and rate limiting (R3–R5).
    pub fn request(&mut self, hz: u16) {
        self.request = match self.params {
            Some(p) if hz != 0 => hz.clamp(p.min_run_hz(), p.max_hz()),
            _ => hz,
        };
    }
    /// Start with the latch of the run before: a restart does not clear it.
    pub fn latch(&mut self) {
        self.fault = Fault::Latched;
    }
    /// Clear a latch only in response to a deliberate local user action (R6–R7).
    /// Returns true and resets attempts and the pulse-less budget only if latched;
    /// in Healthy and Backoff states returns false without changing anything.
    /// The last output is unchanged until `step`; other inhibits remain effective.
    pub fn clear_fault(&mut self) -> bool {
        if self.fault != Fault::Latched {
            return false;
        }
        self.attempts = 0;
        self.pulseless_run_ms = 0;
        self.fault = Fault::None;
        true
    }
    /// Most recent output.
    #[must_use]
    pub const fn output(&self) -> Output {
        self.out
    }
    /// Number of stalls since the last reset.
    #[must_use]
    pub const fn stall_attempts(&self) -> u8 {
        self.attempts
    }
    /// Advance safety using boot-relative milliseconds and the latest inputs.
    /// Call on every door edge and periodically; apply the returned drive
    /// verbatim. Stops are immediate, while starts and changes are limited
    /// (R1–R9, R12–R14). Backwards time while running records a stall (R8, R14).
    pub fn step(&mut self, now: Instant, inputs: Inputs) -> Output {
        let went_backwards = self.previous_step.is_some_and(|previous| now < previous);
        // Every stored timestamp comes from this clamped clock, so a backwards
        // glitch can neither shorten a backoff nor bypass the rate limit (R14).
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
            if inhibit.is_empty() && self.request != 0 {
                self.monitor_stall(now, inputs.tach_pulses, params);
                inhibit = inhibit.union(self.stall_inhibit());
            }
            let target = if inhibit.is_empty() {
                NonZeroU16::new(self.request).map_or(Drive::Stop, Drive::Run)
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
    fn supervision_fault(
        &mut self,
        now: Instant,
        went_backwards: bool,
        params: MotorParams,
    ) -> bool {
        let Some(previous) = self.previous_step else {
            return false;
        };
        let backwards = matches!(self.out.drive, Drive::Run(_)) && went_backwards;
        let gap = matches!(self.out.drive, Drive::Run(hz) if hz.get() >= params.stall_threshold_hz())
            && now.millis_since(previous) >= u64::from(params.stall_window_ms());
        if backwards || gap {
            self.record_stall(now, params);
            true
        } else {
            false
        }
    }

    /// Accumulate monitored run time across stops, recording a stall at the budget.
    fn pulse_less_budget(&mut self, now: Instant, pulses: u32, params: MotorParams) {
        if !matches!(self.out.drive, Drive::Run(hz) if hz.get() >= params.stall_threshold_hz()) {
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
            u64::from(params.spinup_grace_ms()).saturating_add(u64::from(params.stall_window_ms()));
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
    fn expire_backoff(&mut self, now: Instant, params: MotorParams) {
        if let Fault::Backoff { since } = self.fault
            && now.millis_since(since) >= u64::from(params.retry_backoff_ms())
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
    fn monitor_stall(&mut self, now: Instant, pulses: u32, params: MotorParams) {
        let Some(start) = self.armed_since else {
            return;
        };
        let grace_end = Instant(start.0.saturating_add(u64::from(params.spinup_grace_ms())));
        if now < grace_end {
            if pulses > 0 {
                self.last_pulse = Some(now);
            }
            return;
        }
        let baseline = self
            .last_pulse
            .map_or(grace_end, |t| core::cmp::max(t, grace_end));
        if now.millis_since(baseline) >= u64::from(params.stall_window_ms()) {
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
            .is_some_and(|t| now.millis_since(t) >= u64::from(params.healthy_reset_ms()))
        {
            self.attempts = 0;
        }
    }

    /// Count a stall and enter either retry backoff or the persistent latch.
    fn record_stall(&mut self, now: Instant, params: MotorParams) {
        self.pulseless_run_ms = 0;
        self.attempts = self.attempts.saturating_add(1);
        self.fault = if self.attempts > params.max_retries() {
            Fault::Latched
        } else {
            Fault::Backoff { since: now }
        };
    }

    /// Stops bypass the limit; all other output changes observe the last change.
    fn rate_limit(&mut self, now: Instant, target: Drive, params: MotorParams) -> Drive {
        let allowed = self
            .last_change
            .is_none_or(|t| now.millis_since(t) >= u64::from(params.min_change_interval_ms()));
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
    fn update_monitoring(&mut self, now: Instant, next: Drive, params: MotorParams) {
        let monitored = matches!(next, Drive::Run(hz) if hz.get() >= params.stall_threshold_hz());
        let was_monitored =
            matches!(self.out.drive, Drive::Run(hz) if hz.get() >= params.stall_threshold_hz());
        if !monitored {
            self.armed_since = None;
            self.last_pulse = None;
            self.healthy_since = None;
        } else if !was_monitored {
            self.armed_since = Some(now);
            self.last_pulse = None;
            self.healthy_since = None;
        }
    }
}
