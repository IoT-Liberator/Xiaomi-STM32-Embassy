/// What the control task does for a gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Key pressed: a chirp when key sounds are on.
    Chirp,
    /// Both keys reached 5 s: a beep when key sounds are on.
    Beep,
    /// Next mode in the stock cycle.
    NextMode,
    /// Previous mode on the three-mode serial panel.
    PreviousMode,
    /// Next brightness: bright → dim → off → bright.
    NextBrightness,
    /// Power on or off.
    SetPower(bool),
    /// Set or release the local child lock.
    ChildLock(bool),
    /// Show the latest filter estimate.
    FilterLife,
    /// Clear transient feedback.
    Main,
    /// Toggle the plasma stage.
    Plasma,
    /// Rear key: change the QR page or ask the current host for pairing.
    PairingKey,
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

impl Effect {
    /// Apply a local setting once, before the next timestamped action.
    /// Non-setting effects belong to the panel, link or application.
    ///
    /// # Errors
    /// A request outside the controller's configured domain.
    #[inline]
    pub fn apply(self, ctl: &mut crate::Controller) -> Result<(), crate::Reject> {
        use crate::{Mode, Request, panel};
        let request = match self {
            Self::SetPower(on) => Request::SetPower(on),
            Self::SetSound(on) => Request::SetBuzzer(on),
            Self::ChildLock(on) => Request::SetChildLock(on),
            Self::Unlock | Self::Pairing { unlock: true } | Self::NetworkReset { unlock: true } => {
                Request::SetChildLock(false)
            }
            Self::NextMode | Self::NextBrightness => {
                let change = if self == Self::NextMode {
                    panel::next_mode_for(ctl)
                } else {
                    panel::next_brightness(ctl.settings())
                };
                for request in change.requests() {
                    ctl.apply(request)?;
                }
                return Ok(());
            }
            Self::PreviousMode => Request::SetMode(match ctl.settings().mode {
                Mode::Auto => Mode::Favorite,
                Mode::Favorite => Mode::Sleep,
                Mode::Sleep => Mode::Auto,
                Mode::Manual => return Ok(()),
            }),
            _ => return Ok(()),
        };
        ctl.apply(request)?;
        Ok(())
    }
}
