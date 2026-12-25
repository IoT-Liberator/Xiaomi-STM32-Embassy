//! The limits and times the motor supervisor works with, checked once at the start (rule R10 of
//! `docs/SUPERVISOR.md`). The board supplies the values, [`crate::Supervisor`] reads them.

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
