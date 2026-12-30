//! Motor calibration, contact and restart contracts, and observed waveforms.
//! The board owns the physical interlocks and emergency stop. All OLED boards
//! use the same request and feedback path in apps/purifier/src/motor/mod.rs.
mod supply;
use purifier_core::{
    fan::RpmTimer,
    motor::{RpmLimits, RpmSupervisor},
    profile::{Rpm, SpeedProfile},
};
pub use supply::Supply;

/// When an opening withdraws demand. Every opening inhibits drive immediately.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpeningPolicy {
    /// Require a fresh command even after a short opening in stall backoff.
    StopOnEdge,
    /// Cancel only a run interrupted by a sustained opening.
    ConfirmRunning {
        /// Minimum continuous open interval before refusing a new power request.
        after_ms: u16,
    },
}

/// The panel gestures allowed to acknowledge a latched stall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RestartPolicy {
    /// Only an explicit restart confirmation on the fault screen.
    Confirmation,
    /// A locally initiated off-to-on transition also counts with closed covers.
    ConfirmationOrPower,
}

/// Secondary outputs requested in the same control pass as the RPM.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct SwitchedOutputs {
    /// Switched motor rail of the 4 and 4 Pro.
    pub rail: bool,
    /// Ionizer or plasma stage.
    pub ionizer: bool,
    /// UV lamp.
    pub uv: bool,
}

/// An edge counted by the tachometer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    /// Count a low-to-high transition.
    Rising,
    /// Count a high-to-low transition.
    Falling,
}

/// Physical drive configuration and its operating contract.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorProfile {
    /// Independent drive limits, when the speed table alone
    /// does not describe the drive's allowed range.
    pub limits: Option<RpmLimits>,
    /// Cancellation policy after the immediate hardware stop.
    pub open: OpeningPolicy,
    /// Accepted local acknowledgement of a fault.
    pub restart: RestartPolicy,
    /// Timer kernel frequency, after the APB timer multiplier.
    pub timer_hz: u32,
    /// Nominal RPM to register conversion.
    pub codec: RpmTimer,
    /// True for inverted PWM1.
    pub active_low: bool,
    /// Selected feedback edge.
    pub tach: Edge,
    /// Counted edges per revolution.
    pub pulses_per_rev: u32,
}

impl MotorProfile {
    /// Build the same safety authority for host replay and the motor executor.
    /// Missing or invalid limits inhibit drive.
    #[must_use]
    pub fn supervisor(self, speeds: &SpeedProfile) -> RpmSupervisor {
        if let Some(limits) = self.limits {
            return RpmSupervisor::validated(Some(limits));
        }
        let limits = Rpm::new(speeds.sleep_rpm)
            .zip(speeds.auto_rpm.last().copied().and_then(Rpm::new))
            .map(|(low, high)| RpmLimits::for_range(low, high));
        RpmSupervisor::validated(limits)
    }

    /// The whole-Hz protocol reports the applied clock in RPM. The other
    /// contracts retain nominal RPM, including on timers that truncate to Hz.
    #[must_use]
    pub fn reported_target(self, applied: Rpm) -> u16 {
        match self.codec {
            RpmTimer::WholeHz32 { .. } => applied.whole_hz_rpm(),
            _ => applied.get(),
        }
    }
}

// On both segment drives monitoring starts with the first output. The first
// millisecond beyond six seconds without feedback latches, without a retry.
const fn segment_limits(minimum: u16, maximum: u16) -> RpmLimits {
    RpmLimits {
        spinup_grace_ms: 0,
        stall_window_ms: 6001,
        max_retries: 0,
        ..RpmLimits::for_range(Rpm::new(minimum).unwrap(), Rpm::new(maximum).unwrap())
    }
}

/// Both 3C revisions accept the full direct Favorite range.
pub const MB4_LIMITS: RpmLimits = segment_limits(
    *crate::segmented::DIRECT_FAVORITE_RPM.start() as u16,
    *crate::segmented::DIRECT_FAVORITE_RPM.end() as u16,
);
/// 4 Lite uses the calibrated endpoints of its indexed speed table.
pub const RMB1_LIMITS: RpmLimits = segment_limits(crate::RMB1.sleep_rpm, crate::RMB1.auto_rpm[5]);

/// 3H drive envelope. Preserve stall monitoring from the lowest applied
/// speed (97 Hz, 388 RPM) and the existing 2200 RPM maximum.
pub const MB3_LIMITS: RpmLimits =
    RpmLimits::for_range(Rpm::new(388).unwrap(), Rpm::new(2200).unwrap());

const MB3_TIMER_HZ: u32 = 56_000_000;

/// 3H TIM5_CH2. The tachometer input is PA0.
pub const MB3: MotorProfile = MotorProfile {
    limits: Some(MB3_LIMITS),
    open: OpeningPolicy::ConfirmRunning { after_ms: 250 },
    restart: RestartPolicy::Confirmation,
    timer_hz: MB3_TIMER_HZ,
    codec: RpmTimer::WholeHz32 {
        timer_hz: MB3_TIMER_HZ,
    },
    active_low: false,
    tach: Edge::Rising,
    pulses_per_rev: 15,
};

/// Elite preserves half-Hz setpoints. TIM3_CH2 is active low.
pub const MEB1: MotorProfile = MotorProfile {
    limits: None,
    open: OpeningPolicy::StopOnEdge,
    restart: RestartPolicy::ConfirmationOrPower,
    timer_hz: 72_000_000,
    codec: RpmTimer::Direct16 {
        psc: 71,
        counter_hz: 1_000_000,
    },
    active_low: true,
    tach: Edge::Falling,
    pulses_per_rev: 15,
};
/// 4 uses a true 1 MHz counter.
pub const MB5: MotorProfile = MotorProfile {
    limits: None,
    open: OpeningPolicy::StopOnEdge,
    restart: RestartPolicy::ConfirmationOrPower,
    timer_hz: 72_000_000,
    codec: RpmTimer::Truncated16 {
        psc: 71,
        numerator: 1_000_000,
    },
    active_low: false,
    tach: Edge::Falling,
    pulses_per_rev: 15,
};
/// 4 Pro writes PSC 576, despite a 125000 numerator.
pub const VB4: MotorProfile = MotorProfile {
    codec: RpmTimer::Truncated16 {
        psc: 576,
        numerator: 125_000,
    },
    ..MB5
};
/// Smartmi writes PSC 960 at 120 MHz and uses the same numerator as 4 Pro.
pub const ZA1: MotorProfile = MotorProfile {
    timer_hz: 120_000_000,
    codec: RpmTimer::Truncated16 {
        psc: 960,
        numerator: 125_000,
    },
    ..MB5
};
