//! Motor calibration, contact and restart contracts, and observed waveforms.
//! The board owns the physical interlocks and emergency stop. All OLED boards
//! use the same request and feedback path in apps/purifier/src/motor/interrupt.rs.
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

/// How the drive's switched motor supply responds to the application.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MotorRail {
    /// The drive and its hardware supply sequencer govern the rail.
    FollowsDrive,
    /// Keep a separate rail latched after power-on until the grille opens.
    HoldUntilGrilleOpens,
}

/// Fixed-frequency command format shared by the sampled and interrupt adapters.
/// Timer width and prescaling belong to the selected timer peripheral.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PulseDrive {
    /// Permitted speed range and feedback deadlines.
    pub limits: &'static RpmLimits,
    /// Rising tachometer edges per revolution.
    pub pulses_per_rev: u32,
    /// Cancellation policy after the electrical cut-off.
    pub open: OpeningPolicy,
    /// Local acknowledgement of a stalled fan.
    pub restart: RestartPolicy,
}

/// A waveform contract has no storage, radio, or presentation settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drive {
    /// Integer-Hz waveform with rising-edge feedback.
    Pulse(PulseDrive),
    /// Prescaled waveform with a calibrated period and duty convention.
    Timer(MotorProfile),
}

impl Drive {
    /// Counted feedback edges for one shaft revolution, independent of the waveform.
    pub const fn pulses_per_rev(self) -> u32 {
        match self {
            Self::Pulse(pulse) => pulse.pulses_per_rev,
            Self::Timer(timer) => timer.pulses_per_rev,
        }
    }

    /// Bind an unscaled whole-Hz command to the board's motor clock.
    pub const fn buffered(self, board: &crate::Board) -> MotorProfile {
        match self {
            Self::Timer(profile) => profile,
            Self::Pulse(pulse) => MotorProfile {
                limits: Some(*pulse.limits),
                minimum_start_ms: 0,
                rail: MotorRail::FollowsDrive,
                open: pulse.open,
                restart: pulse.restart,
                codec: RpmTimer::WholeHz32 {
                    timer_hz: board.clocks.timer,
                },
                active_low: false,
                tach: Edge::Rising,
                pulses_per_rev: pulse.pulses_per_rev,
            },
        }
    }
}

/// Physical drive configuration and its operating contract.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorProfile {
    /// Independent drive limits, when the speed table alone
    /// does not describe the drive's allowed range.
    pub limits: Option<RpmLimits>,
    /// Initial interval at minimum speed after a new runnable request.
    pub minimum_start_ms: u16,
    /// Policy of the fitted motor supply.
    pub rail: MotorRail,
    /// Cancellation policy after the immediate hardware stop.
    pub open: OpeningPolicy,
    /// Accepted local acknowledgement of a fault.
    pub restart: RestartPolicy,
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
    /// Drive envelope for the selected motor. When the hardware has no
    /// separate limits, use its unmodified factory speed endpoints.
    #[must_use]
    pub fn limits_for(self, speeds: &SpeedProfile) -> Option<RpmLimits> {
        let limits = self.limits.or_else(|| {
            let minimum = Rpm::new(speeds.sleep_rpm)?;
            let maximum = Rpm::new(*speeds.auto_rpm.last()?)?;
            Some(RpmLimits::for_range(minimum, maximum))
        })?;
        limits.validate().ok()?;
        Some(limits)
    }

    /// Build the same safety authority for host replay and the motor executor.
    /// Missing or invalid limits inhibit drive.
    #[must_use]
    pub fn supervisor(self, speeds: &SpeedProfile) -> RpmSupervisor {
        RpmSupervisor::for_timer(self.limits_for(speeds), self.codec)
    }
}

// On both segment drives monitoring starts with the first output. The first
// millisecond beyond six seconds without feedback latches, without a retry.
#[cfg(any(mb4, mb4a, rmb1))]
const fn segment_limits(minimum: u16, maximum: u16) -> RpmLimits {
    RpmLimits {
        spinup_grace_ms: 0,
        stall_window_ms: 6001,
        max_retries: 0,
        ..RpmLimits::for_range(Rpm::new(minimum).unwrap(), Rpm::new(maximum).unwrap())
    }
}

/// Both 3C revisions accept the full direct Favorite range.
#[cfg(any(mb4, mb4a))]
pub const MB4_LIMITS: RpmLimits = segment_limits(
    *crate::numeric::DIRECT_FAVORITE_RPM.start() as u16,
    *crate::numeric::DIRECT_FAVORITE_RPM.end() as u16,
);
/// 4 Lite uses the calibrated endpoints of its indexed speed table.
#[cfg(rmb1)]
pub const RMB1_LIMITS: RpmLimits = {
    let speeds = &crate::catalogue::rmb1::motor::SPEEDS;
    segment_limits(speeds.sleep_rpm, speeds.auto_rpm[5])
};

#[cfg(mb3)]
/// Electrical drive resolved by the selected product.
pub const MB3: MotorProfile = crate::catalogue::mb3::PRODUCT
    .drive
    .buffered(crate::catalogue::mb3::PRODUCT.board);
#[cfg(mb3)]
pub use crate::catalogue::mb3::motor::LIMITS as MB3_LIMITS;
#[cfg(any(meb1, mb5))]
pub(crate) const COUNTER_HZ: u32 = 1_000_000;

#[cfg(meb1)]
/// Electrical drive resolved by the selected product.
pub const MEB1: MotorProfile = crate::catalogue::meb1::PRODUCT
    .drive
    .buffered(crate::catalogue::meb1::PRODUCT.board);
#[cfg(any(mb5, vb4, za1))]
pub(crate) const fn truncated_drive(codec: RpmTimer) -> MotorProfile {
    MotorProfile {
        limits: None,
        minimum_start_ms: 0,
        rail: MotorRail::FollowsDrive,
        open: OpeningPolicy::StopOnEdge,
        restart: RestartPolicy::ConfirmationOrPower,
        codec,
        active_low: false,
        tach: Edge::Falling,
        pulses_per_rev: 15,
    }
}

#[cfg(mb5)]
/// Electrical drive resolved by the selected product.
pub const MB5: MotorProfile = crate::catalogue::mb5::PRODUCT
    .drive
    .buffered(crate::catalogue::mb5::PRODUCT.board);
// These drives write the divisor itself to PSC, leaving one extra clock
// per counter tick. Preserve the observed waveform and numerator.
#[cfg(any(vb4, za1))]
pub(crate) const fn slow_counter(board: &crate::Board) -> RpmTimer {
    let numerator = 125_000;
    RpmTimer::Truncated16 {
        psc: board.clocks.prescaler(numerator) + 1,
        numerator,
    }
}

#[cfg(vb4)]
/// Electrical drive resolved by the selected product.
pub const VB4: MotorProfile = crate::catalogue::vb4::PRODUCT
    .drive
    .buffered(crate::catalogue::vb4::PRODUCT.board);
#[cfg(za1)]
/// Electrical drive resolved by the selected product.
pub const ZA1: MotorProfile = crate::catalogue::za1::PRODUCT
    .drive
    .buffered(crate::catalogue::za1::PRODUCT.board);
