//! Simulated panel gestures and the held stop input.

use crate::products::Panel;
use crate::{Fan, Speed, properties::Setting};

/// Decoded gestures observed in fan simulations. No pin assignment,
/// electrical polarity or hold duration is implied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelAction {
    /// Start at the retained setting or advance one preset while running.
    Speed,
    /// Toggle oscillation while running.
    Swing,
    /// Cancel the running request. The panel determines whether lock inhibits stop.
    Stop,
}

impl Fan {
    /// Handle one simulated panel event. Return the accepted settings mask
    /// for the journal, including zero for an accepted volatile action.
    pub fn panel(&mut self, action: PanelAction) -> Option<u8> {
        let supported = match (self.product.controls.panel, action) {
            (Panel::LockableStop, PanelAction::Stop) => !self.child_lock,
            (Panel::LockableStop, _) => false,
            (Panel::SpeedSwingAndStop, PanelAction::Stop) => true,
            (Panel::SpeedSwingAndStop, _) => !self.child_lock,
        };
        if !supported {
            return None;
        }
        let setting = match action {
            PanelAction::Speed if self.on => {
                self.select_speed(Speed::Gear(
                    self.wind.gear(self.product.gears) % self.product.gear_count() + 1,
                ));
                Setting::Gear
            }
            PanelAction::Speed => {
                self.set_power(true);
                Setting::Power
            }
            PanelAction::Swing if self.on => {
                self.oscillating = !self.oscillating;
                Setting::Swing
            }
            PanelAction::Stop if self.on => {
                self.set_power(false);
                Setting::Power
            }
            PanelAction::Swing | PanelAction::Stop => return None,
        };
        Some(self.settings_mask(Some(setting)))
    }

    /// Sample the current held stop request on each pass through the
    /// control loop. Unlocking while it remains asserted cancels demand.
    /// A release has no effect, and a past request is never replayed.
    pub fn sample_held_stop(&mut self, asserted: bool) -> Option<u8> {
        if asserted && self.product.controls.panel == Panel::LockableStop {
            self.panel(PanelAction::Stop)
        } else {
            None
        }
    }
}
