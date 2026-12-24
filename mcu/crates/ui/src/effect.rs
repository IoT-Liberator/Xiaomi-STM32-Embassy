/// What the control task does for a gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Key pressed: a chirp when key sounds are on.
    Chirp,
    /// Both keys reached 5 s: a beep when key sounds are on.
    Beep,
    /// Next mode in the stock cycle.
    NextMode,
    /// Next brightness: bright → dim → off → bright.
    NextBrightness,
    /// Power on or off.
    SetPower(bool),
    /// Key sounds on or off.
    SetSound(bool),
    /// Ask the ESP32 for a pairing window and its code (MIIO extensions).
    MatterCode,
    /// Ask the ESP32 for a pairing window (MIIO extensions); `unlock` takes the child lock off first.
    Pairing {
        /// Child lock off too.
        unlock: bool,
    },
    /// Send `restore` to the ESP32 (MIIO); `unlock` takes the child lock off first.
    NetworkReset {
        /// Child lock off too.
        unlock: bool,
    },
    /// Factory reset: child lock off, defaults, and the ESP32 told (`restore`).
    FactoryReset,
    /// Child lock off, nothing else.
    Unlock,
    /// Filter life back to 100 %.
    ResetFilter,
    /// Clear the motor fault latch.
    RestartFan,
    /// A short touch while the child lock is on (MIIO event 8:1, child-lock trigger).
    LockedTouch,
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
