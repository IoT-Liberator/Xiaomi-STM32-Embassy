//! Simulated panel gestures and the legacy stop input.

use crate::{Fan, Speed, properties::Setting};
use smartmi_link::{Dialect, Model};

/// Decoded gestures observed in fan simulations. No pin assignment,
/// electrical polarity or hold duration is implied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelAction {
    /// Start at the retained setting or advance one preset while running.
    Speed,
    /// Toggle oscillation while running.
    Swing,
    /// Cancel the running request. Only ZA5 permits this while locked.
    Stop,
}

impl Fan {
    /// Handle one simulated panel event. Return the accepted settings mask
    /// for the journal, including zero for an accepted volatile action.
    pub fn panel(&mut self, action: PanelAction) -> Option<u8> {
        // Legacy trials identify only a lockable stop. In ZA5 simulations
        // a hold stopped a running fan even with the controls locked.
        let za5 = self.model() == Model::Za5;
        let supported = match action {
            PanelAction::Speed | PanelAction::Swing => za5 && !self.child_lock,
            PanelAction::Stop => za5 || !self.child_lock,
        };
        if !supported {
            return None;
        }
        let setting = match action {
            PanelAction::Speed if self.on => {
                self.select_speed(Speed::Gear(self.wind.gear() % 4 + 1));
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

    /// Sample the current legacy stop request on each pass through the
    /// control loop. Unlocking while it remains asserted cancels demand.
    /// A release has no effect, and a past request is never replayed.
    pub fn sample_legacy_stop(&mut self, asserted: bool) -> Option<u8> {
        if asserted && self.model().dialect() == Dialect::Legacy {
            self.panel(PanelAction::Stop)
        } else {
            None
        }
    }
}
