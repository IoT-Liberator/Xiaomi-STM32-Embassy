//! The limits and times the motor supervisor works with, checked once at the start
//! (`docs/apps/purifier/motor-supervision.md`). The board supplies the values, [`crate::RpmSupervisor`] reads them.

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

/// Shared stall and retry policy. RPM limits differ between products, but every supervisor monitors stalls from its lowest speed.
pub(crate) mod timing {
    pub const SPINUP_GRACE_MS: u32 = 5_000;
    pub const STALL_WINDOW_MS: u32 = 2_000;
    pub const RETRY_BACKOFF_MS: u32 = 10_000;
    pub const MAX_RETRIES: u8 = 2;
    pub const HEALTHY_RESET_MS: u32 = 30_000;
    pub const MIN_CHANGE_INTERVAL_MS: u32 = 500;
}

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
}
