//! Identify uses one whole-second timer for both display technologies.

/// Maximum duration of a Service 91 identify request.
pub use miio_device::profile::ranges::IDENTIFY_MAX_S;
/// Equal bright and dark phases.
pub const IDENTIFY_BLINK_MS: u64 = 500;

/// One deadline is enough because requests are a whole number of blink periods.
#[derive(Clone, Copy, Debug, Default)]
pub struct Identify(u64);
impl Identify {
    /// Initially inactive.
    pub const OFF: Self = Self(0);

    /// Restart the timer, or cancel it with zero seconds.
    pub fn start(&mut self, now: u64, seconds: u32) {
        let duration = u64::from(seconds.min(u32::from(IDENTIFY_MAX_S))).saturating_mul(1000);
        self.0 = now.saturating_add(duration);
    }

    /// Bright first, then dark. None releases the panel to its regular owner.
    #[must_use]
    pub fn phase(self, now: u64) -> Option<bool> {
        let left = self.0.checked_sub(now)?.checked_sub(1)?;
        Some(!left.checked_div(IDENTIFY_BLINK_MS)?.is_multiple_of(2))
    }
}
