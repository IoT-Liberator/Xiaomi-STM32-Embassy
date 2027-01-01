//! Translate sampled keys and serial gestures into panel input events.

use purifier_core::{
    Instant,
    button::{Button, ButtonConfig, Press},
};

/// Qualify one logical key. The board converts physical samples to active high.
pub struct KeyInput<K> {
    key: K,
    button: Button,
}

impl<K: Copy> KeyInput<K> {
    /// The initial state is unknown. A key already held on startup is ignored.
    pub const fn new(key: K, timing: ButtonConfig) -> Self {
        Self {
            key,
            button: Button::new(timing),
        }
    }

    /// The edge drives gestures. The separately qualified press is for
    /// observations only and never performs a control action.
    pub fn sample(&mut self, at_ms: u64, pressed: bool) -> (Option<Edge<K>>, Option<Press>) {
        let before = self.button.level();
        let press = self.button.sample(Instant::from_millis(at_ms), pressed);
        let edge = match (before, self.button.level()) {
            (Some(was), Some(down)) if was != down => Some(Edge {
                at_ms,
                key: self.key,
                down,
            }),
            _ => None,
        };
        (edge, press)
    }
}

/// Qualifier for decoded five-gesture serial input. The transport validates
/// frames and the profile selects the action. No synthetic key edges are sent.
#[derive(Default)]
pub struct SerialGestures {
    repeats: u8,
}

impl SerialGestures {
    /// Supply the ID from one validated frame, or None to break a sequence.
    /// The first four codes are immediate. The fifth needs eight consecutive
    /// observations. A disabled sensor clears any pending sequence.
    pub fn qualify(&mut self, enabled: bool, id: Option<u8>) -> Option<u8> {
        match (enabled, id) {
            (true, Some(id @ 1..=4)) => {
                self.repeats = 0;
                Some(id)
            }
            (true, Some(5)) => {
                self.repeats = self.repeats.saturating_add(1);
                if self.repeats == 8 {
                    self.repeats = 0;
                    Some(5)
                } else {
                    None
                }
            }
            _ => {
                self.repeats = 0;
                None
            }
        }
    }
}

/// A debounced key transition. A key is a board's logical role, independent
/// of the sampling method, pin polarity and identifier used for diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Edge<K> {
    /// Time of the qualified transition in milliseconds since boot.
    pub at_ms: u64,
    /// Product-specific key role.
    pub key: K,
    /// True on press, false on release.
    pub down: bool,
}
