//! Output choices for Appliance in the control task and in host replay.
//! `runtime/ports.rs` starts tasks on every OLED board. The 3H filter lifetime
//! comes from EEPROM (`storage/filter.rs` and `storage/eeprom.rs`), the key tone from
//! `ui/buzzer.rs` and `purifier_boards::BEEP`, and indicators from `ui/indicators.rs`.
//! Output ownership keeps the task and control loop from counting wear twice.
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
    Continuous,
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
    /// An independent interrupt task already implements cancellation and debounce.
    pub contact_debounced_by_motor: bool,
    /// Stop the second output rail after a grille interlock.
    pub switched_rail: bool,
    /// Minimum-speed start interval required by the drive.
    pub minimum_start_ms: u16,
    /// The factory protocol reports an explicit power refusal at an open contact.
    pub refuse_open: bool,
    /// Preserve power when accepting factory settings.
    pub preserve_power: bool,
    /// Report the target as one of the three preset levels.
    pub report_speed_level: bool,
    /// Storage, lamps and sound have independent tasks on this wiring.
    pub dedicated_output_tasks: bool,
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
            contact_debounced_by_motor: true,
            switched_rail: false,
            minimum_start_ms: 0,
            refuse_open: false,
            preserve_power: false,
            report_speed_level: false,
            dedicated_output_tasks: true,
            indicators: SeparateTask,
            sensor: Continuous,
            treatment: None,
        },
        Hardware::Meb1 => OutputProfile {
            motor: motor::MEB1,
            voice: Voice::Elite,
            filter: Lifetime {
                hours: 8200,
                floor: false,
            },
            contact_debounced_by_motor: false,
            switched_rail: false,
            minimum_start_ms: 0,
            refuse_open: false,
            preserve_power: true,
            report_speed_level: false,
            dedicated_output_tasks: false,
            indicators: ThreeColourWithKeys,
            sensor: WithPower { lag_ms: 0 },
            treatment: PlasmaAndUv,
        },
        Hardware::Mb5 => switched_rail(motor::MB5, Voice::Four),
        Hardware::Vb4 => switched_rail(motor::VB4, Voice::Pro),
        Hardware::Za1 => OutputProfile {
            motor: motor::ZA1,
            voice: Voice::Smartmi,
            filter: Lifetime {
                hours: 3500,
                floor: true,
            },
            contact_debounced_by_motor: false,
            switched_rail: false,
            minimum_start_ms: 0,
            refuse_open: false,
            preserve_power: false,
            report_speed_level: false,
            dedicated_output_tasks: false,
            indicators: BandWithKeys,
            sensor: WithPower { lag_ms: 2000 },
            treatment: None,
        },
    }
}

const fn switched_rail(motor: motor::MotorProfile, voice: Voice) -> OutputProfile {
    OutputProfile {
        motor,
        voice,
        filter: Lifetime {
            hours: purifier_profiles::FILTER_HOURS_MB5_VB4 as u32,
            floor: false,
        },
        contact_debounced_by_motor: false,
        switched_rail: true,
        minimum_start_ms: 500,
        refuse_open: true,
        preserve_power: false,
        report_speed_level: true,
        dedicated_output_tasks: false,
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
