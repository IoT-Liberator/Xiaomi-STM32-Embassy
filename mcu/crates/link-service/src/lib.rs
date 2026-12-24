//! Sans-I/O host link of the MCU: MIIO with our service 91 extension (`docs/MIIO_EXTENSIONS.md`).
//! The relationship between motor clock Hz and RPM is not known.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

mod front;
mod qr;
pub mod stock;
pub use front::{Front, IDENTIFY_MAX_S, Identity, LINE_OUT, MIIO_UPDATE_STOP_MAX_MS};
pub use miio_device::{Commission, EXTENSION_VERSION, LastStop, NetState};
pub use qr::{QrRequest, QrShow};
pub use stock::Stock;

use purifier_core::{Controller, Mode};

/// Firmware version, as 91:5 spells it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FwVersion {
    /// Major.
    pub major: u16,
    /// Minor.
    pub minor: u16,
    /// Patch.
    pub patch: u16,
    /// Build.
    pub build: u32,
}

/// The build number of 91:5 from `FIRMWARE_BUILD`, eight hex digits that xtask
/// takes from the commit. 0 without one.
#[must_use]
pub const fn build(hex: Option<&str>) -> u32 {
    let Some(text) = hex else { return 0 };
    match u32::from_str_radix(text, 16) {
        Ok(number) => number,
        Err(_) => 0,
    }
}

/// Measured and target fan speed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Motor {
    /// Measured speed, rpm.
    pub rpm: u16,
    /// Speed the controller aims for, rpm.
    pub target_rpm: u16,
}

/// What was read from the filter tag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FilterTag {
    /// UID, as read.
    pub uid: [u8; 7],
    /// Pages 4–7; `None` when they could not be read.
    pub pages: Option<[u8; 16]>,
}

/// What the particle sensor reports beyond PM2.5; each `None` where the sensor has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Particles {
    /// PM1.0, µg/m³.
    pub pm1: Option<u16>,
    /// PM10, µg/m³.
    pub pm10: Option<u16>,
    /// Speed of the sensor's own fan.
    pub fan: Option<u16>,
    /// Serial number.
    pub serial: Option<[u16; 5]>,
    /// Header byte of its frames, 0x42, 0x43 or 0x44.
    pub kind: Option<u8>,
}

impl Particles {
    /// What stays known of the sensor without a fresh reading.
    #[must_use]
    pub const fn stale(self) -> Self {
        Self {
            pm1: None,
            pm10: None,
            fan: None,
            ..self
        }
    }
}

/// Safety state sampled from the supervisor.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// Filter life, or `None` when unknown.
    pub filter: Option<purifier_core::FilterLife>,
    /// Drive stopped and tach quiet for the standstill time.
    pub standstill: bool,
    /// PM2.5 in µg/m³; `None` = no valid reading.
    pub pm25: Option<u16>,
    /// Temperature in 0.1 °C.
    pub temp: Option<i16>,
    /// Relative humidity in 0.1 %.
    pub rh: Option<u16>,
    /// Temperature/humidity sensor fault.
    pub th_fault: bool,
    /// Settings EEPROM unreadable or not recognised.
    pub nvm_fault: bool,
    /// PM sensor has been silent for the stale limit.
    pub pm_fault: bool,
    /// Door is open.
    pub door_open: bool,
    /// Stall retry backoff is active.
    pub stall_backoff: bool,
    /// Motor fault is latched.
    pub latched: bool,
    /// Curve state for 91:30 (see [`curve_state`]); `None` = not reported.
    pub curve: Option<CurveState>,
    /// Measured and target speed; `None` until the first window.
    pub motor: Option<Motor>,
    /// Filter tag; `None` until a tag has been read.
    pub filter_tag: Option<FilterTag>,
    /// PM1.0, PM10 and the particle sensor's own values.
    pub particles: Particles,
}

/// What the curve layer produced in the latest control pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveOutput {
    /// One-minute PM2.5 mean in 0.1 µg/m³.
    pub pm25_avg_x10: Option<u16>,
    /// Target after cap and dead band; 0 outside the curve rows.
    pub curve_target: u16,
    /// Command after the ramp; 0 outside the curve rows.
    pub ramp_cmd: u16,
}

/// The fields of 91:30 in their order (`MIIO_EXTENSIONS.md` §5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveState {
    /// The fields; `None` is an absent optional value.
    pub fields: [Option<i32>; miio_device::CURVE_FIELDS],
    /// The curve rows are active (bit 2 of 91:2).
    pub active: bool,
}

/// The 91:30 record for the controller and the latest curve pass.
#[must_use]
pub fn curve_state(ctl: &Controller, out: CurveOutput) -> CurveState {
    let settings = ctl.settings();
    let set = |set| {
        let slot = ctl.curve(set);
        [
            i32::from(slot.rev),
            i32::from(slot.params.gamma_x100),
            i32::from(slot.params.offset),
            i32::from(slot.params.cap),
        ]
    };
    let [a0, a1, a2, a3] = set(purifier_core::CurveSet::Auto);
    let [s0, s1, s2, s3] = set(purifier_core::CurveSet::Sleep);
    CurveState {
        fields: [
            Some(i32::from(settings.power)),
            Some(i32::from(mode_code(settings.mode))),
            Some(i32::from(ctl.mode_gen())),
            Some(i32::from(ctl.last_mode_cause())),
            Some(i32::from(ctl.curve_active())),
            Some(a0),
            Some(a1),
            Some(a2),
            Some(a3),
            Some(s0),
            Some(s1),
            Some(s2),
            Some(s3),
            out.pm25_avg_x10.map(i32::from),
            Some(i32::from(out.curve_target)),
            Some(i32::from(out.ramp_cmd)),
        ],
        active: ctl.curve_active(),
    }
}

/// Modes 0/1/2/3 are Auto/Sleep/Favorite/Manual (MIIO 2:5).
#[must_use]
pub const fn mode_code(mode: Mode) -> u8 {
    match mode {
        Mode::Auto => 0,
        Mode::Sleep => 1,
        Mode::Favorite => 2,
        Mode::Manual => 3,
    }
}

/// The mode of a MIIO 2:5 code.
#[must_use]
pub const fn mode_from_code(code: i32) -> Option<Mode> {
    match code {
        0 => Some(Mode::Auto),
        1 => Some(Mode::Sleep),
        2 => Some(Mode::Favorite),
        3 => Some(Mode::Manual),
        _ => None,
    }
}

/// Fault codes of 91:3 (`MIIO_EXTENSIONS.md` §3).
pub mod fault {
    /// Stall retry backoff.
    pub const MOTOR_STALL: u16 = 1 << 0;
    /// Latched motor fault.
    pub const MOTOR_LATCHED: u16 = 1 << 1;
    /// Particle sensor silent.
    pub const PM_SENSOR: u16 = 1 << 2;
    /// Temperature/humidity sensor fault.
    pub const TH_SENSOR: u16 = 1 << 3;
    /// Settings EEPROM unreadable or not recognised.
    pub const NVM: u16 = 1 << 5;
}

/// The 91:3 mask of a snapshot.
#[must_use]
pub fn fault_mask(snap: &Snapshot) -> u16 {
    [
        (snap.stall_backoff, fault::MOTOR_STALL),
        (snap.latched, fault::MOTOR_LATCHED),
        (snap.pm_fault, fault::PM_SENSOR),
        (snap.th_fault, fault::TH_SENSOR),
        (snap.nvm_fault, fault::NVM),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .fold(0, |mask, (_, bit)| mask | bit)
}

/// One flag per supervisor condition that is reported to the host: either the current levels,
/// or the conditions that became asserted since the link task last looked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupervisorLevels {
    /// The door is open.
    pub door_open: bool,
    /// A stall retry backoff is active.
    pub stall_backoff: bool,
    /// The motor fault is latched.
    pub latched: bool,
}

/// The word through which the supervisor hands its levels to the link task.
///
/// It holds the current level of each condition and, for each, a sticky flag that is set
/// when the level *becomes* asserted and cleared when the link task takes it. A level that
/// merely stays asserted does not set the flag again: otherwise a door that was reported
/// open and then closed would look like a second opening.
pub mod status_word {
    use super::SupervisorLevels;

    const DOOR_OPEN: u32 = 1 << 0;
    const STALL_BACKOFF: u32 = 1 << 1;
    const LATCHED: u32 = 1 << 2;
    const LEVELS: u32 = DOOR_OPEN | STALL_BACKOFF | LATCHED;
    /// The sticky flag of each level sits this many bits higher.
    const SEEN_SHIFT: u32 = 8;

    const fn bits(levels: SupervisorLevels) -> u32 {
        (if levels.door_open { DOOR_OPEN } else { 0 })
            | (if levels.stall_backoff {
                STALL_BACKOFF
            } else {
                0
            })
            | (if levels.latched { LATCHED } else { 0 })
    }

    const fn from_bits(bits: u32) -> SupervisorLevels {
        SupervisorLevels {
            door_open: bits & DOOR_OPEN != 0,
            stall_backoff: bits & STALL_BACKOFF != 0,
            latched: bits & LATCHED != 0,
        }
    }

    /// The word after the supervisor published `levels` on top of `previous`.
    #[must_use]
    pub const fn published(previous: u32, levels: SupervisorLevels) -> u32 {
        let now = bits(levels);
        let rising = now & !(previous & LEVELS);
        (previous & !LEVELS) | now | (rising << SEEN_SHIFT)
    }

    /// The word with the levels alone: no flag is kept or set.
    #[must_use]
    pub const fn levels_only(levels: SupervisorLevels) -> u32 {
        bits(levels)
    }

    /// Whether publishing `levels` on top of `previous` changes a level.
    #[must_use]
    pub const fn level_changes(previous: u32, levels: SupervisorLevels) -> bool {
        previous & LEVELS != bits(levels)
    }

    /// The word after the link task took the flags.
    #[must_use]
    pub const fn taken(word: u32) -> u32 {
        word & LEVELS
    }

    /// The current levels in `word`.
    #[must_use]
    pub const fn now(word: u32) -> SupervisorLevels {
        from_bits(word & LEVELS)
    }

    /// The conditions that became asserted since the flags were last taken.
    #[must_use]
    pub const fn seen(word: u32) -> SupervisorLevels {
        from_bits((word >> SEEN_SHIFT) & LEVELS)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const CLOSED: SupervisorLevels = SupervisorLevels {
            door_open: false,
            stall_backoff: false,
            latched: false,
        };
        const OPEN: SupervisorLevels = SupervisorLevels {
            door_open: true,
            ..CLOSED
        };

        #[test]
        fn a_sustained_level_is_flagged_once() {
            let mut word = published(0, OPEN);
            assert!(seen(word).door_open && now(word).door_open);
            word = taken(word);
            // Several supervisor steps with the door still open, then it closes.
            for _ in 0..3 {
                assert!(!level_changes(word, OPEN));
                word = published(word, OPEN);
            }
            assert!(level_changes(word, CLOSED));
            word = published(word, CLOSED);
            assert_eq!(
                seen(word),
                CLOSED,
                "the reported opening must not be flagged again"
            );
            assert_eq!(now(word), CLOSED);
        }

        #[test]
        fn an_opening_that_ended_before_the_take_is_still_flagged() {
            let mut word = published(0, OPEN);
            word = published(word, CLOSED);
            word = published(word, CLOSED);
            assert!(seen(word).door_open && !now(word).door_open);
            word = taken(word);
            assert_eq!((seen(word), now(word)), (CLOSED, CLOSED));
        }

        #[test]
        fn each_level_has_its_own_flag_and_taking_keeps_the_levels() {
            let all = SupervisorLevels {
                door_open: true,
                stall_backoff: true,
                latched: true,
            };
            let stall = SupervisorLevels {
                stall_backoff: true,
                ..CLOSED
            };
            let mut word = published(0, stall);
            assert_eq!(seen(word), stall);
            word = taken(word);
            word = published(word, all);
            assert_eq!(
                seen(word),
                SupervisorLevels {
                    stall_backoff: false,
                    ..all
                }
            );
            assert_eq!(now(taken(word)), all);
            assert_eq!(levels_only(all), taken(word));
        }
    }
}
