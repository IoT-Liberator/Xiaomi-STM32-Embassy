//! Contact, power and tone policy for the operator panel.
use super::{Appliance, Request, Tone, voice};
use purifier_profiles::tone::Speaker;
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
        let speaker = Speaker::new(voice(self.io.model()));
        let now = self.ctl.settings();
        let opened = contacts & !self.io.contacts != 0;
        let closed = contacts == 0 && self.io.contacts != 0;
        let update = self.io.link.update_hold();
        let offered = update && !self.io.held_for_update;
        self.io.held_for_update = update;
        // Smartmi uses the key marker. Elite, 4 and 4 Pro follow setting changes.
        let key = core::mem::take(&mut self.io.key_pressed);
        // An early local press acknowledges input without treating the
        // pending EEPROM read as a power transition.
        if !self.io.settled {
            return (key && now.buzzer && !update).then_some(Tone::Key);
        }
        let Some(before) = self.io.before.replace(now) else {
            return now
                .buzzer
                .then_some(if now.power { Tone::Up } else { Tone::Down });
        };
        if now.child_lock != before.child_lock && speaker.lock_is_loud() {
            return Some(Tone::Lock);
        }
        if !now.buzzer {
            return None;
        }
        let power = now.power != before.power;
        if offered {
            Some(Tone::Update)
        } else if update {
            None
        } else if speaker.announces_opening() && opened {
            Some(Tone::Open)
        } else if power && speaker.follows_settings() {
            match (now.power, speaker.announces_opening() && contacts != 0) {
                (true, _) => Some(Tone::Up),
                (false, true) => None,
                (false, false) => Some(Tone::Down),
            }
        } else if opened && !now.power {
            Some(Tone::Open)
        } else if closed {
            Some(Tone::Closed)
        } else if !speaker.follows_settings() {
            key.then_some(Tone::Key)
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
