//! Observed timer encodings. These data describe waveform generation only.
//! Board crates own the concrete peripherals, interlocks and emergency stop.
use purifier_core::fan::RpmTimer;

/// An edge counted by the tachometer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    /// Count a low-to-high transition.
    Rising,
    /// Count a high-to-low transition.
    Falling,
}

/// A waveform and tach configuration in the timer's native units.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MotorProfile {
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

const MB3_TIMER_HZ: u32 = 56_000_000;

/// 3H TIM5_CH2. The tachometer input is PA0.
pub const MB3: MotorProfile = MotorProfile {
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
