//! Fan products. Open each declaration for the board, radio contract and
//! operating preferences. No loader or physical drive contract is known.
use crate::Mode;
use appliance::{Execution, Identity};
use fan_boards::Board;
use smartmi_link::{Protocol, Revision};
pub mod resources;

pub(crate) mod wind;
pub mod za3;
pub mod za4;
pub mod za5;

/// The family registry for inspection and tests. The entries are partial
/// specifications and cannot be passed to an image packer.
pub const ALL: &[&ProductSpec] = &[&za3::PRODUCT, &za4::PRODUCT, &za5::PRODUCT];

/// A standing fan with electrical observations and a control request model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProductSpec {
    /// Commercial identity and product selector.
    pub identity: Identity,
    /// Provisional board map.
    pub board: &'static Board,
    /// Scheduling of application requests.
    pub execution: Execution,
    /// Exact model identifier and independently observed radio versions.
    pub protocol: Protocol,
    /// Gear presets and the percentage ranges they represent.
    pub(crate) gears: &'static [wind::Gear],
    /// Preferences, controls and admissible requests.
    pub(crate) controls: Controls,
}

impl ProductSpec {
    pub(crate) const fn gear_count(&self) -> u8 {
        self.gears.len() as u8
    }

    pub(crate) const fn checked(self) -> Self {
        assert!(
            self.resolve_resources().is_ok(),
            "invalid observed board resource plan"
        );
        assert!(
            matches!(self.execution, Execution::Cooperative),
            "fan requires cooperative request processing"
        );
        assert!(
            self.gears.len() <= u8::MAX as usize,
            "fan gear must fit in a settings byte"
        );
        let mut upper = 0;
        let mut gears = self.gears;
        while let [gear, rest @ ..] = gears {
            assert!(
                upper < gear.preset_percent && gear.preset_percent <= gear.upper_percent,
                "fan preset lies outside its gear range"
            );
            upper = gear.upper_percent;
            gears = rest;
        }
        assert!(upper == 100, "fan gears must cover 1 to 100 percent");
        let c = self.controls;
        assert!(
            c.brightness_at_boot <= c.brightness_max,
            "fan startup brightness exceeds the panel range"
        );
        assert!(
            c.min_angle <= c.angle_without_storage && c.angle_without_storage <= c.max_angle,
            "fan startup angle is outside the oscillation range"
        );
        self
    }
}

/// Decoded gestures. The stop-only input is sampled continuously and locked
/// with the panel. The separate stop gesture remains available under lock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Panel {
    LockableStop,
    SpeedSwingAndStop,
}

/// The named straight-speed request needs power and selects straight wind.
/// A speed request that preserves the mode may also start the fan.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Percentage {
    StraightWhenRunning,
    StartInSelectedMode,
}

/// Settings accepted by the fan and normalization on a cold restart.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Buzzer {
    Levels,
    Switch,
}

impl Buzzer {
    pub(crate) const fn max(self) -> u8 {
        match self {
            Self::Levels => 2,
            Self::Switch => 1,
        }
    }

    pub(crate) fn at_boot(self, value: u8) -> Option<u8> {
        (value <= self.max()).then_some(if value == 0 { 0 } else { self.max() })
    }
}

/// A lock checkpoint is only restored after an interrupted run in the
/// specified MCU revision. All other cold starts clear the lock.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Lock {
    Volatile,
    Checkpoint { restore_in: Revision },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Controls {
    pub panel: Panel,
    pub percentage: Percentage,
    pub show_gear_on_boot: bool,
    pub min_angle: u8,
    pub max_angle: u8,
    pub brightness_max: u8,
    pub brightness_at_boot: u8,
    pub buzzer: Buzzer,
    pub lock: Lock,
    pub mode_without_storage: Mode,
    pub angle_without_storage: u8,
    pub max_delay_seconds: i32,
}

/// Shared by the two products with held stop and three brightness levels.
const HELD_STOP_CONTROLS: Controls = Controls {
    panel: Panel::LockableStop,
    percentage: Percentage::StraightWhenRunning,
    show_gear_on_boot: false,
    min_angle: 0,
    max_angle: 120,
    brightness_max: 2,
    brightness_at_boot: 0,
    buzzer: Buzzer::Levels,
    lock: Lock::Volatile,
    mode_without_storage: Mode::Straight,
    angle_without_storage: 0,
    max_delay_seconds: i32::MAX,
};
