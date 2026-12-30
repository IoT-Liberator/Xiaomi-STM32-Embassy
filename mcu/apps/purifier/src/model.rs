//! OLED firmware identity and output profiles for the control task and replay.
//! `MODEL` follows the selector from build.rs. `outputs` follows its electrical
//! design. Registration begins in `mcu/crates/purifier-models/src/lib.rs`,
//! with exact wire identity and speeds in `mcu/crates/profiles/src/wire.rs`.
use crate::filter::Lifetime;
use product_inputs::Model;
use purifier_profiles::Hardware;
use purifier_profiles::{motor, tone::SoundSet};

/// The selected firmware identity, even when two products share a board.
#[cfg(feature = "board")]
pub const MODEL: Model = match selected_model(env!("PRODUCT")) {
    Some(model) => model,
    None => panic!("the selected product has no OLED profile"),
};

// Cargo uppercases feature names. build.rs exports the canonical spelling
// from Target::all. Resolve it from the same registry without a runtime table.
#[cfg(any(feature = "board", test))]
const fn selected_model(feature: &str) -> Option<Model> {
    let mut models = Model::ALL.as_slice();
    while let [model, rest @ ..] = models {
        if model.id().eq_ignore_ascii_case(feature) {
            return Some(*model);
        }
        models = rest;
    }
    None
}

#[test]
fn each_product_feature_selects_its_own_identity() {
    for model in Model::ALL {
        assert_eq!(selected_model(model.id()), Some(model));
    }
    assert_eq!(selected_model(""), None);
}

#[derive(Clone, Copy)]
pub(crate) enum Indicators {
    ThreeColour,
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
    sounds: SoundSet,
    pub feedback: crate::power_and_tone::FeedbackPolicy,
    pub filter: Lifetime,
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
            sounds: SoundSet::Chirp,
            feedback: crate::power_and_tone::FeedbackPolicy {
                settings: false,
                contacts: false,
                startup: false,
                muted_lock: false,
                update: false,
            },
            filter: Lifetime {
                hours: 3500,
                floor: true,
            },
            switched_rail: false,
            minimum_start_ms: 0,
            refuse_open: false,
            preserve_power: false,
            report_speed_level: false,
            indicators: ThreeColour,
            sensor: Continuous,
            treatment: None,
        },
        Hardware::Meb1 => OutputProfile {
            sounds: SoundSet::StruckChime,
            feedback: crate::power_and_tone::FeedbackPolicy {
                settings: true,
                contacts: true,
                startup: true,
                muted_lock: false,
                update: true,
            },
            filter: Lifetime {
                hours: 8200,
                floor: false,
            },
            switched_rail: false,
            minimum_start_ms: 0,
            refuse_open: false,
            preserve_power: true,
            report_speed_level: false,
            indicators: ThreeColourWithKeys,
            sensor: WithPower { lag_ms: 0 },
            treatment: PlasmaAndUv,
        },
        Hardware::Mb5 => switched_rail(SoundSet::HighPiezo),
        Hardware::Vb4 => switched_rail(SoundSet::Melody),
        Hardware::Za1 => OutputProfile {
            sounds: SoundSet::LowPiezo,
            feedback: crate::power_and_tone::FeedbackPolicy {
                settings: false,
                contacts: true,
                startup: true,
                muted_lock: false,
                update: false,
            },
            filter: Lifetime {
                hours: 3500,
                floor: true,
            },
            switched_rail: false,
            minimum_start_ms: 0,
            refuse_open: false,
            preserve_power: false,
            report_speed_level: false,
            indicators: BandWithKeys,
            sensor: WithPower { lag_ms: 2000 },
            treatment: None,
        },
    }
}

const fn switched_rail(sounds: SoundSet) -> OutputProfile {
    OutputProfile {
        sounds,
        feedback: crate::power_and_tone::FeedbackPolicy {
            settings: true,
            contacts: true,
            startup: true,
            muted_lock: true,
            update: true,
        },
        filter: Lifetime {
            hours: purifier_profiles::FILTER_HOURS_MB5_VB4 as u32,
            floor: false,
        },
        switched_rail: true,
        minimum_start_ms: 500,
        refuse_open: true,
        preserve_power: false,
        report_speed_level: true,
        indicators: Indicators::TwoColour,
        sensor: SensorSchedule::Periodic { initial_ms: 4500 },
        treatment: Treatment::Ionizer,
    }
}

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
