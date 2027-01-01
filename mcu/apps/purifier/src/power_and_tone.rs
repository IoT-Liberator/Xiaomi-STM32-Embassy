//! Contact, power and tone policy for the operator panel.
use super::{Appliance, Numeric, Request, Tone};
use purifier_core::Settings;

fn transition(
    before: Settings,
    now: Settings,
    opened: bool,
    closed: bool,
    key: bool,
) -> Option<Tone> {
    if !now.buzzer {
        return None;
    }
    if opened {
        return Some(Tone::Open);
    }
    if closed {
        return Some(Tone::Closed);
    }
    if now.power != before.power {
        Some(if now.power { Tone::Up } else { Tone::Down })
    } else if now.child_lock != before.child_lock {
        Some(Tone::Lock)
    } else if key
        || (now.mode, now.fan_level, now.favorite_level, now.brightness)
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

fn startup_feedback(settings: Settings) -> Option<Tone> {
    settings
        .buzzer
        .then_some(if settings.power { Tone::Up } else { Tone::Down })
}

impl Appliance<Numeric> {
    /// Select feedback after the polled pass. The snapshot follows EEPROM
    /// restore so replaying a preference cannot resemble an operator action.
    pub fn feedback(
        &mut self,
        before: Settings,
        was_open: bool,
        ready: bool,
        first_settled: bool,
        key: bool,
    ) -> Option<Tone> {
        let now = self.settings();
        let cue = if first_settled {
            startup_feedback(now)
        } else if ready {
            let open = self.contact_open();
            transition(before, now, open && !was_open, !open && was_open, key)
        } else {
            (key && now.buzzer).then_some(Tone::Key)
        };
        // This loader contract refuses in-application update requests.
        audible_feedback(cue, self.take_identify_chirp(), false)
    }
}

/// Identify bypasses the key preference. An update hold suppresses both inputs.
pub fn audible_feedback(cue: Option<Tone>, identify: bool, update: bool) -> Option<Tone> {
    if update {
        None
    } else if identify {
        Some(Tone::Key)
    } else {
        cue
    }
}

impl Appliance {
    /// Protocol-level refusal in addition to the independent hardware cutoff.
    #[must_use]
    pub fn refuses_power(&self, contacts: u8) -> bool {
        contacts != 0
            && matches!(
                crate::product(self.io.model()).wire.open_contact_reply,
                miio_device::profile::OpenContactReply::Refuse
            )
    }

    /// An open door or lid switches the unit off, once the link has seen it
    /// open while on. Closing it changes nothing.
    pub(super) fn contacts(&mut self, contacts: u8) {
        if contacts != 0 && self.io.contacts == 0 {
            self.invalidate_filter_tag();
        } else if contacts == 0 && self.io.contacts != 0 {
            self.io.rescan = true;
        }
        // Wire acknowledgement is independent of drive cancellation timing.
        self.io.link.model_state.power_refused = self.refuses_power(contacts);
        // A qualified opening is delivered separately by the motor supervisor.
        // Every edge still invalidates the tag, even during qualification.
        if !matches!(
            crate::motor(self.io.model()).open,
            purifier_profiles::motor::OpeningPolicy::StopOnEdge
        ) {
            return;
        }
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
        let now = self.ctl.settings();
        let opened = contacts & !self.io.contacts != 0;
        let closed = contacts == 0 && self.io.contacts != 0;
        let update = self.io.link.update_hold();
        let key = core::mem::take(&mut self.io.key_pressed);
        // An early local press acknowledges input without treating the
        // pending EEPROM read as a power transition.
        if !self.io.settled {
            return (key && now.buzzer && !update).then_some(Tone::Key);
        }
        let before = self.io.before.replace(now);
        if update {
            return None;
        }
        let tone = match before {
            Some(before) => transition(before, now, opened, closed, key),
            None => startup_feedback(now),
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
    #[test]
    fn identify_overrides_an_ordinary_cue_but_respects_update_hold() {
        for cue in [None, Some(Tone::Open)] {
            assert_eq!(audible_feedback(cue, true, false), Some(Tone::Key));
            assert_eq!(audible_feedback(cue, false, false), cue);
            assert_eq!(audible_feedback(cue, true, true), None);
            assert_eq!(audible_feedback(cue, false, true), None);
        }
    }

    #[test]
    fn mute_suppresses_lock_contacts_and_key_acknowledgements() {
        let start = Settings {
            buzzer: false,
            child_lock: false,
            ..Settings::FACTORY
        };
        let locked = Settings {
            child_lock: true,
            ..start
        };
        assert_eq!(transition(start, locked, false, false, true), None);
        assert_eq!(transition(start, start, true, false, true), None);
        assert_eq!(transition(start, start, false, true, false), None);
    }

    #[test]
    fn contacts_take_priority_over_confirmations() {
        let start = Settings {
            buzzer: true,
            child_lock: false,
            ..Settings::FACTORY
        };
        let locked = Settings {
            child_lock: true,
            ..start
        };
        assert_eq!(
            transition(start, locked, true, false, true),
            Some(Tone::Open)
        );
        assert_eq!(
            transition(start, locked, false, false, true),
            Some(Tone::Lock)
        );
        assert_eq!(
            transition(start, start, false, false, true),
            Some(Tone::Key)
        );
        assert_eq!(transition(start, start, false, false, false), None);
    }
}
