//! Contact, power and tone policy shared by Elite, 4, 4 Pro and Smartmi.
use super::{Appliance, Request, Tone, voice};
use purifier_profiles::tone::Speaker;
impl Appliance {
    /// An open door or lid switches the unit off, once the link has seen it
    /// open while on. Closing it changes nothing.
    pub(super) fn contacts(&mut self, contacts: u8) {
        // The 4 and 4 Pro refuse to switch on with a result of their own. The others
        // accept it and stay off.
        self.link.model_state.power_refused = contacts != 0 && self.fourth_generation();
        // A short opening is latched by the IRQ. Complete its automatic
        // switch-off even if the contact has closed since the first report.
        let pending = core::mem::take(&mut self.shut);
        if pending || (contacts != 0 && self.ctl.settings().power) {
            if pending || !self.before.is_some_and(|s| s.power) {
                if (contacts | self.contacts) & 2 != 0 {
                    self.rail = false;
                }
                let _ = self.ctl.apply(Request::SetPower(false));
            } else {
                self.shut = true;
            }
        }
        if contacts == 0 && self.contacts != 0 {
            self.filter.forget();
            self.tag_present = false;
            self.rescan = true;
        }
    }

    /// The tone for what has changed since the last pass.
    pub(super) fn tone(&mut self, contacts: u8) -> Option<Tone> {
        let speaker = Speaker::new(voice(self.model));
        let now = self.ctl.settings();
        let opened = contacts & !self.contacts != 0;
        let closed = contacts == 0 && self.contacts != 0;
        let update = self.link.update_hold();
        let offered = update && !self.held_for_update;
        self.held_for_update = update;
        let key = core::mem::take(&mut self.key_pressed);
        let Some(before) = self.before.replace(now) else {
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
