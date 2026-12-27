//! Output choices for Appliance in the control task and in host replay.
//! `runtime/ports.rs` starts tasks on every OLED board. The 3H filter lifetime
//! comes from EEPROM (`storage/filter.rs` and `storage/eeprom.rs`), the key tone from
//! `ui/buzzer.rs` and `purifier_boards::BEEP`, and indicators from `ui/indicators.rs`.
//! The Mb3 arm below describes the generic API.
//! For new models see `mcu/crates/purifier-models/src/lib.rs`. Bind the new
//! selector below. Reuse an existing Hardware arm for identical electronics.
//! Wire bindings and speeds live in crates/profiles/src/{wire,lib}.rs.
use crate::outputs::Lifetime;
use product_inputs::Model;
use purifier_profiles::Hardware;
use purifier_profiles::{motor, tone::Voice};

/// The selected firmware identity. Board pins follow the hardware feature.
#[cfg(feature = "mb3")]
pub const MODEL: Model = Model::Mb3;
/// The selected firmware identity.
#[cfg(feature = "meb1")]
pub const MODEL: Model = Model::Meb1;
/// The selected firmware identity.
#[cfg(feature = "mb5")]
pub const MODEL: Model = Model::Mb5;
/// The selected firmware identity.
#[cfg(feature = "vb4")]
pub const MODEL: Model = Model::Vb4;
/// The selected firmware identity.
#[cfg(feature = "za1")]
pub const MODEL: Model = Model::Za1;

#[derive(Clone, Copy)]
pub(crate) enum Indicators {
    SeparateTask,
    TwoColour,
    ThreeColourWithKeys,
    BandWithKeys,
}

#[derive(Clone, Copy)]
pub(crate) enum SensorSchedule {
    Periodic { initial_ms: u16 },
    WithPower { lag_ms: u16 },
}

#[derive(Clone, Copy)]
pub(crate) enum Treatment {
    None,
    Ionizer,
    PlasmaAndUv,
}

pub(crate) struct OutputProfile {
    motor: motor::MotorProfile,
    voice: Voice,
    pub filter: Lifetime,
    pub indicators: Indicators,
    pub sensor: SensorSchedule,
    pub treatment: Treatment,
}

pub(crate) const fn outputs(model: Model) -> OutputProfile {
    use Indicators::*;
    use SensorSchedule::*;
    use Treatment::*;
    match model.hardware() {
        Hardware::Mb3 => OutputProfile {
            motor: motor::MB3,
            voice: Voice::ThreeH,
            filter: Lifetime {
                hours: 3500,
                floor: false,
            },
            indicators: SeparateTask,
            sensor: Periodic { initial_ms: 0 },
            treatment: None,
        },
        Hardware::Meb1 => OutputProfile {
            motor: motor::MEB1,
            voice: Voice::Elite,
            filter: Lifetime {
                hours: 8200,
                floor: false,
            },
            indicators: ThreeColourWithKeys,
            sensor: WithPower { lag_ms: 0 },
            treatment: PlasmaAndUv,
        },
        Hardware::Mb5 => fourth_generation(motor::MB5, Voice::Four),
        Hardware::Vb4 => fourth_generation(motor::VB4, Voice::Pro),
        Hardware::Za1 => OutputProfile {
            motor: motor::ZA1,
            voice: Voice::Smartmi,
            filter: Lifetime {
                hours: 3500,
                floor: true,
            },
            indicators: BandWithKeys,
            sensor: WithPower { lag_ms: 2000 },
            treatment: None,
        },
    }
}

const fn fourth_generation(motor: motor::MotorProfile, voice: Voice) -> OutputProfile {
    OutputProfile {
        motor,
        voice,
        filter: Lifetime {
            hours: 7000,
            floor: false,
        },
        indicators: Indicators::TwoColour,
        sensor: SensorSchedule::Periodic { initial_ms: 4500 },
        treatment: Treatment::Ionizer,
    }
}

/// Electrical parameters remain separate from the speed tables.
#[must_use]
pub const fn motor(model: Model) -> motor::MotorProfile {
    outputs(model).motor
}

/// The buzzer's tones of each model.
#[must_use]
pub const fn voice(model: Model) -> Voice {
    outputs(model).voice
}
