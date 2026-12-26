//! Output choices for a purifier. Adding hardware starts at Model in
//! `mcu/crates/slot-image/src/product.rs`. Wire bindings and Auto tables live
//! in `crates/profiles/src/wire.rs` and `lib.rs`. A panel is a separate peripheral.
use crate::outputs::Lifetime;
use product_inputs::Model;
use purifier_profiles::{motor, tone::Voice};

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
    match model {
        Model::Mb3 => OutputProfile {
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
        Model::Meb1 => OutputProfile {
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
        Model::Mb5 | Model::Vb4 => {
            let (motor, voice) = match model {
                Model::Mb5 => (motor::MB5, Voice::Four),
                _ => (motor::VB4, Voice::Pro),
            };
            OutputProfile {
                motor,
                voice,
                filter: Lifetime {
                    hours: 7000,
                    floor: false,
                },
                indicators: TwoColour,
                sensor: Periodic { initial_ms: 4500 },
                treatment: Ionizer,
            }
        }
        Model::Za1 => OutputProfile {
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
