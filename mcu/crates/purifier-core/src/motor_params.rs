//! The limits and times the motor supervisor works with, checked once at the start
//! (`docs/SUPERVISOR.md`). The board supplies the values, [`crate::Supervisor`] reads them.

use core::num::NonZeroU16;

/// Limits in the same speed unit as the requests, thresholds and output.
/// These are safety parameters, distinct from a list of stock operating points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeedLimits<S> {
    /// Lowest nonzero target.
    pub minimum: S,
    /// Highest permitted target.
    pub maximum: S,
    /// Begin tach monitoring here.
    pub stall_threshold: S,
    /// Initial pulse grace period.
    pub spinup_grace_ms: u32,
    /// No-pulse window.
    pub stall_window_ms: u32,
    /// Delay before retry.
    pub retry_backoff_ms: u32,
    /// Retry budget before latching.
    pub max_retries: u8,
    /// Continuous healthy run before clearing the retry counter.
    pub healthy_reset_ms: u32,
    /// Minimum time between non-stop changes.
    pub min_change_interval_ms: u32,
}

/// Unvalidated tuning values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorParamsRaw {
    /// Minimum running frequency in Hz, nonzero and at most the threshold.
    pub min_run_hz: u16,
    /// Maximum permitted frequency in Hz, at least the threshold.
    pub max_hz: u16,
    /// Minimum frequency in Hz for stall monitoring.
    pub stall_threshold_hz: u16,
    /// Per-episode spin-up grace in milliseconds; also part of the cumulative budget.
    pub spinup_grace_ms: u32,
    /// Nonzero no-pulse timeout in milliseconds.
    pub stall_window_ms: u32,
    /// Backoff in milliseconds, at least the minimum change interval.
    pub retry_backoff_ms: u32,
    /// Retries after the first stall; at most 10, zero means immediate latch.
    pub max_retries: u8,
    /// Armed healthy interval in milliseconds required to reset attempts.
    pub healthy_reset_ms: u32,
    /// Minimum interval in milliseconds between changes to Run; at least 500.
    pub min_change_interval_ms: u32,
}

/// Shared stall and retry policy. Clock and RPM limits differ between
/// products, but every supervisor monitors stalls from its lowest speed.
pub(crate) mod timing {
    pub const SPINUP_GRACE_MS: u32 = 5_000;
    pub const STALL_WINDOW_MS: u32 = 2_000;
    pub const RETRY_BACKOFF_MS: u32 = 10_000;
    pub const MAX_RETRIES: u8 = 2;
    pub const HEALTHY_RESET_MS: u32 = 30_000;
    pub const MIN_CHANGE_INTERVAL_MS: u32 = 500;
}

impl MotorParamsRaw {
    /// Apply the shared policy to a fan clock in whole Hz.
    #[must_use]
    pub const fn for_clock(min_run_hz: u16, max_hz: u16) -> Self {
        Self {
            min_run_hz,
            max_hz,
            stall_threshold_hz: min_run_hz,
            spinup_grace_ms: timing::SPINUP_GRACE_MS,
            stall_window_ms: timing::STALL_WINDOW_MS,
            retry_backoff_ms: timing::RETRY_BACKOFF_MS,
            max_retries: timing::MAX_RETRIES,
            healthy_reset_ms: timing::HEALTHY_RESET_MS,
            min_change_interval_ms: timing::MIN_CHANGE_INTERVAL_MS,
        }
    }
}

/// Validated tuning values.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorParams(SpeedLimits<NonZeroU16>);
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
        let (Some(minimum), Some(stall_threshold), Some(maximum)) = (
            NonZeroU16::new(r.min_run_hz),
            NonZeroU16::new(r.stall_threshold_hz),
            NonZeroU16::new(r.max_hz),
        ) else {
            return Err(ParamsError::Frequency);
        };
        if r.min_run_hz > r.stall_threshold_hz || r.stall_threshold_hz > r.max_hz {
            return Err(ParamsError::Frequency);
        }
        let limits = SpeedLimits {
            minimum,
            maximum,
            stall_threshold,
            spinup_grace_ms: r.spinup_grace_ms,
            stall_window_ms: r.stall_window_ms,
            retry_backoff_ms: r.retry_backoff_ms,
            max_retries: r.max_retries,
            healthy_reset_ms: r.healthy_reset_ms,
            min_change_interval_ms: r.min_change_interval_ms,
        };
        match limits.validate_timing() {
            Ok(()) => Ok(Self(limits)),
            Err(error) => Err(error),
        }
    }

    pub(crate) const fn limits(self) -> SpeedLimits<NonZeroU16> {
        self.0
    }
    /// Minimum running command.
    #[must_use]
    pub const fn min_run_hz(self) -> u16 {
        self.0.minimum.get()
    }
    /// Maximum command.
    #[must_use]
    pub const fn max_hz(self) -> u16 {
        self.0.maximum.get()
    }
    /// Stall detection threshold.
    #[must_use]
    pub const fn stall_threshold_hz(self) -> u16 {
        self.0.stall_threshold.get()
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

impl<S> SpeedLimits<S> {
    pub(crate) const fn validate_timing(&self) -> Result<(), ParamsError> {
        if self.stall_window_ms == 0 {
            return Err(ParamsError::StallWindow);
        }
        if self.min_change_interval_ms < 500 {
            return Err(ParamsError::ChangeInterval);
        }
        if self.retry_backoff_ms < self.min_change_interval_ms {
            return Err(ParamsError::Backoff);
        }
        if self.healthy_reset_ms < self.stall_window_ms {
            return Err(ParamsError::HealthyReset);
        }
        if self.max_retries > 10 {
            return Err(ParamsError::MaxRetries);
        }
        Ok(())
    }

    pub(crate) fn try_map<T>(self, convert: impl Fn(S) -> Option<T>) -> Option<SpeedLimits<T>> {
        Some(SpeedLimits {
            minimum: convert(self.minimum)?,
            maximum: convert(self.maximum)?,
            stall_threshold: convert(self.stall_threshold)?,
            spinup_grace_ms: self.spinup_grace_ms,
            stall_window_ms: self.stall_window_ms,
            retry_backoff_ms: self.retry_backoff_ms,
            max_retries: self.max_retries,
            healthy_reset_ms: self.healthy_reset_ms,
            min_change_interval_ms: self.min_change_interval_ms,
        })
    }
}
