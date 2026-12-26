//! Output choices for Appliance in the Ports loop and in host replay.
//! On the 3H, `runtime/mb3.rs` starts separate tasks. Its filter lifetime
//! comes from EEPROM (`mb3/filter.rs` and `mb3/nv.rs`), the key tone from
//! `mb3/beep.rs` and `purifier_boards::BEEP`, and indicators from `mb3/aqi_led.rs`.
//! The Mb3 arm below describes the generic API.
//! Adding hardware starts at Model in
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
        Model::Mb5 => fourth_generation(motor::MB5, Voice::Four),
        Model::Vb4 => fourth_generation(motor::VB4, Voice::Pro),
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
