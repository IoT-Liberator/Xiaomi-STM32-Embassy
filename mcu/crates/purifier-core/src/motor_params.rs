//! The limits and times the motor supervisor works with, checked once at the start
//! (`docs/SUPERVISOR.md`). The board supplies the values, [`crate::Supervisor`] reads them.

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
