//! Contact, power and tone policy for the operator panel.
use super::{Appliance, Request, Tone};
use purifier_core::Settings;

/// Audible panel events are independent of pitch, strike and decay.
/// Identify is requested directly in runtime/control.rs and obeys update hold.
#[derive(Clone, Copy)]
pub(crate) struct FeedbackPolicy {
    pub settings: bool,
    pub contacts: bool,
    pub startup: bool,
    pub muted_lock: bool,
    pub update: bool,
}

impl FeedbackPolicy {
    fn transition(
        self,
        before: Settings,
        now: Settings,
        opened: bool,
        closed: bool,
        key: bool,
    ) -> Option<Tone> {
        if now.child_lock != before.child_lock && self.muted_lock {
            return Some(Tone::Lock);
        }
        if !now.buzzer {
            return None;
        }
        if self.contacts && opened {
            return Some(Tone::Open);
        }
        if self.contacts && closed {
            return Some(Tone::Closed);
        }
        if !self.settings {
            return key.then_some(Tone::Key);
        }
        if now.power != before.power {
            Some(if now.power { Tone::Up } else { Tone::Down })
        } else if now.child_lock != before.child_lock {
            Some(Tone::Lock)
        } else if (now.mode, now.fan_level, now.favorite_level, now.brightness)
            != (
                before.mode,
                before.fan_level,
                before.favorite_level,
                before.brightness,
            )
        {
            Some(Tone::Key)
        } else {
            None
        }
    }
}

impl Appliance {
    /// Protocol-level refusal in addition to the independent hardware cutoff.
    #[must_use]
    pub fn refuses_power(&self, contacts: u8) -> bool {
        contacts != 0 && self.io.ports().refuse_open
    }

    /// An open door or lid switches the unit off, once the link has seen it
    /// open while on. Closing it changes nothing.
    pub(super) fn contacts(&mut self, contacts: u8) {
        if contacts != 0 && self.io.contacts == 0 {
            self.invalidate_filter_tag();
        } else if contacts == 0 && self.io.contacts != 0 {
            self.io.rescan = true;
        }
        // A qualified opening is delivered separately by the motor supervisor.
        // Every edge still invalidates the tag, even during qualification.
        if !matches!(
            crate::motor(self.io.model()).open,
            purifier_profiles::motor::OpeningPolicy::StopOnEdge
        ) {
            return;
        }
        // The 4 and 4 Pro refuse to switch on with a result of their own. The others
        // accept it and stay off.
        self.io.link.model_state.power_refused = self.refuses_power(contacts);
        // A short opening is latched by the IRQ. Complete its automatic
        // switch-off even if the contact has closed since the first report.
        let pending = core::mem::take(&mut self.io.shut);
        if pending || (contacts != 0 && self.ctl.settings().power) {
            if pending || !self.io.before.is_some_and(|s| s.power) {
                if (contacts | self.io.contacts) & 2 != 0 {
                    self.io.rail = false;
                }
                let _ = self.ctl.apply(Request::SetPower(false));
            } else {
                self.io.shut = true;
            }
        }
    }

    /// The tone for what has changed since the last pass.
    pub(super) fn tone(&mut self, contacts: u8) -> Option<Tone> {
        let policy = self.io.ports().feedback;
        let now = self.ctl.settings();
        let opened = contacts & !self.io.contacts != 0;
        let closed = contacts == 0 && self.io.contacts != 0;
        let update = self.io.link.update_hold();
        let offered = update && !self.io.held_for_update;
        self.io.held_for_update = update;
        let key = core::mem::take(&mut self.io.key_pressed);
        // An early local press acknowledges input without treating the
        // pending EEPROM read as a power transition.
        if !self.io.settled {
            return (key && now.buzzer && !update).then_some(Tone::Key);
        }
        let before = self.io.before.replace(now);
        if update {
            return (offered && now.buzzer && policy.update).then_some(Tone::Update);
        }
        let tone = match before {
            Some(before) => policy.transition(before, now, opened, closed, key),
            None => (policy.startup && now.buzzer).then_some(if now.power {
                Tone::Up
            } else {
                Tone::Down
            }),
        };
        // Open also acknowledges the scheduled shutdown. Count that OFF
        // once in the feedback snapshot so Down cannot interrupt the chime.
        // The next contact edge still generates its own Closed event.
        if self.io.shut && tone == Some(Tone::Open) {
            self.io.before = Some(Settings {
                power: false,
                ..now
            });
        }
        tone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::outputs;
    use product_inputs::Model;
    use purifier_profiles::tone::SoundSet;

    #[test]
    fn changing_the_transducer_cannot_override_mute() {
        let start = Settings {
            buzzer: false,
            child_lock: false,
            ..Settings::FACTORY
        };
        let locked = Settings {
            child_lock: true,
            ..start
        };
        for model in Model::ALL {
            let policy = outputs(model).feedback;
            for set in [
                SoundSet::Chirp,
                SoundSet::HighPiezo,
                SoundSet::Melody,
                SoundSet::StruckChime,
                SoundSet::LowPiezo,
            ] {
                let played = policy
                    .transition(start, locked, false, false, true)
                    .map(|t| t.notes(set));
                assert_eq!(
                    played.is_some_and(|notes| !notes.is_empty()),
                    matches!(model, Model::Mb5 | Model::Vb4)
                );
                assert_eq!(policy.transition(start, start, true, false, true), None);
            }
        }
    }
}
