//! Button roles and timing of each panel, in logical mask order (bit 0 first).
//! The press tracker only needs the wired bits and the permitted two-key chord.
//! Controls resolves these roles against the current power, lock and host state.
use purifier_profiles::Hardware;
use purifier_profiles::Model;

/// A missing Elite sample is tolerable only within its tap window.
pub(crate) const ELITE_TAP_END_MS: u64 = 500;
/// The ring is full at seven seconds. Elite acts on the first millisecond after it.
pub(crate) const HOLD_RING_MS: u32 = 7_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    TouchModeHoldPower,
    BrightnessSoundCode,
    Power,
    ModeAndLock,
    Plasma,
    BrightnessAndPair,
    StartOrAdvance,
    Brightness,
}

pub(crate) enum LongPress {
    Lock,
    Pairing,
    PowerOff,
}

/// The original companion interprets the two-key chord differently.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chord {
    NetworkResetOnRelease,
    FactoryResetWhileHeld,
}

/// The setting-change tones are synthesized by the output policy. Local
/// acknowledgements can instead occur on press or on a completed action.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyTone {
    Press,
    Action,
    Setting,
}

pub(crate) struct KeyMap {
    pub tone: KeyTone,
    roles: &'static [Role],
    pub pair: u8,
    pub chord: Chord,
    pub pair_ms: u64,
    pub pair_when_locked: bool,
    pub restart: u8,
    pub serial_gestures: bool,
    min_tap_ms: u64,
    tap_end_ms: Option<u64>,
    hold_ms: u64,
}

impl KeyMap {
    pub const fn for_model(model: Model) -> &'static Self {
        use Role::*;
        match model.hardware() {
            Hardware::Mb3 => &Self {
                tone: KeyTone::Press,
                roles: &[TouchModeHoldPower, BrightnessSoundCode],
                pair: 0b11,
                chord: Chord::NetworkResetOnRelease,
                pair_ms: super::COMBO_PAIR_MS,
                pair_when_locked: true,
                restart: const { 1 << super::Key::Touch.id() },
                serial_gestures: false,
                min_tap_ms: 0,
                tap_end_ms: None,
                hold_ms: 0,
            },
            Hardware::Meb1 => &Self {
                tone: KeyTone::Setting,
                roles: &[Power, ModeAndLock, Plasma, BrightnessAndPair],
                pair: 0b0110,
                chord: Chord::FactoryResetWhileHeld,
                pair_ms: 9_900,
                pair_when_locked: false,
                restart: 0b0010,
                serial_gestures: false,
                min_tap_ms: 21,
                tap_end_ms: Some(ELITE_TAP_END_MS),
                hold_ms: HOLD_RING_MS as u64 + 1,
            },
            Hardware::Mb5 | Hardware::Vb4 => &Self {
                tone: KeyTone::Setting,
                roles: &[Power, ModeAndLock, BrightnessAndPair],
                pair: 0b011,
                chord: Chord::FactoryResetWhileHeld,
                pair_ms: 6_600,
                pair_when_locked: true,
                restart: 0b010,
                serial_gestures: false,
                min_tap_ms: 30,
                tap_end_ms: None,
                hold_ms: HOLD_RING_MS as u64,
            },
            Hardware::Za1 => &Self {
                tone: KeyTone::Action,
                roles: &[StartOrAdvance, Brightness],
                pair: 0b11,
                chord: Chord::FactoryResetWhileHeld,
                pair_ms: 6_100,
                pair_when_locked: true,
                restart: 0b01,
                serial_gestures: true,
                min_tap_ms: 50,
                // On the front key, power-off takes precedence at two seconds.
                tap_end_ms: Some(5_000),
                hold_ms: 2_000,
            },
        }
    }

    pub fn wired(&self, mask: u8) -> u8 {
        mask & ((1u16 << self.roles.len()) - 1) as u8
    }

    pub fn role(&self, key: u8) -> Option<Role> {
        if !key.is_power_of_two() {
            return None;
        }
        self.roles.get(key.trailing_zeros() as usize).copied()
    }

    pub fn tap(&self, key: u8, elapsed: u64) -> Option<Role> {
        if elapsed < self.min_tap_ms || self.tap_end_ms.is_some_and(|end| elapsed >= end) {
            return None;
        }
        self.role(key)
    }

    pub fn hold(&self, key: u8) -> Option<(LongPress, u64)> {
        let action = match self.role(key)? {
            Role::ModeAndLock => LongPress::Lock,
            Role::BrightnessAndPair => LongPress::Pairing,
            Role::StartOrAdvance => LongPress::PowerOff,
            _ => return None,
        };
        Some((action, self.hold_ms))
    }
}
