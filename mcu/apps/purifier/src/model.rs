//! Runtime output bindings. Each product owns its outputs.rs alongside
//! motor.rs and protocol.rs. The common pass owns execution order and timing.
use product_inputs::Model;
use purifier_profiles::{motor, tone::SoundSet};

/// The selected firmware identity, even when two products share a board.
#[cfg(execution = "async_tasks")]
pub const MODEL: Model = match purifier_profiles::Target::selected(env!("PRODUCT")) {
    Some(purifier_profiles::Target::Oled(model)) => model,
    _ => panic!("buffered adapter requires a panel and property bindings"),
};

pub(crate) use purifier_profiles::outputs::{
    AirLamps, Indicators, KeyLamps, OutputProfile, SensorSchedule, outputs,
};

/// Electrical parameters remain separate from the speed tables.
#[must_use]
pub const fn motor(model: Model) -> motor::MotorProfile {
    purifier_profiles::wire::product(model).motor
}

/// PWM waveforms for the selected output.
#[must_use]
pub const fn sounds(model: Model) -> SoundSet {
    outputs(model).sounds
}
