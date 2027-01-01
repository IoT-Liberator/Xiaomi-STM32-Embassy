//! Debounced releases on the two-key segment panels, including the combined
//! 3C power/mode key. The mode sequence itself belongs to purifier_core::panel.
//! In numeric.rs, `Appliance<Numeric>::power` checks the contact and stall latch
//! before submitting SetPower. polling/mod.rs supplies the shared RPM demand.
use super::{Appliance, Numeric, Request};
use purifier_boards::KeyLayout;
use purifier_core::panel::{Effect, Event, Press};

impl Appliance<Numeric> {
    pub(super) fn cycle_mode(&mut self) {
        let _ = Effect::NextMode.apply(&mut self.ctl);
    }

    /// Sample after checking the contact and the retained stall latch. A press spanning
    /// a stop cannot count as a fresh acknowledgement, even after closure.
    pub fn sample_keys(&mut self, now_ms: u64, down: [bool; 2]) -> bool {
        // A two-key gesture must not become an unlock when Power is
        // released first. Require a new Mode edge after any such overlap.
        if down == [true, true]
            && self.io.board().key_layout == KeyLayout::ModeWithWake
            && self.settings().child_lock
        {
            self.io.panel.keys = [Press::Cancelled; 2];
            return false;
        }
        let mut accepted = false;
        for (index, pressed) in down.into_iter().enumerate() {
            if pressed && self.io.motor.open {
                self.io.panel.keys[index] = Press::Cancelled;
            }
            // These key lines have independent clocks. Unlike an OLED
            // chord, a second press does not replace the first.
            match self.io.panel.keys[index].sample(None, u8::from(pressed), now_ms) {
                Some(Event::Held(elapsed))
                    if index == 1
                        && !down[0]
                        && self.io.board().key_layout == KeyLayout::ModeWithWake
                        && self.settings().child_lock
                        && elapsed >= 7000 =>
                {
                    self.io.panel.keys[index] = Press::Cancelled;
                    let _ = Effect::ChildLock(false).apply(&mut self.ctl);
                    accepted = true;
                }
                Some(Event::Released { elapsed, .. }) if elapsed >= 30 => {
                    accepted |= self.release(index, elapsed);
                }
                _ => {}
            }
        }
        accepted && self.settings().buzzer
    }

    /// Combined uses the same key for power and mode. ModeWithLock
    /// assigns the five-second lock toggle to the separate mode key.
    pub fn release(&mut self, key: usize, held_ms: u64) -> bool {
        if self.io.board().key_layout == KeyLayout::ModeWithLock && key == 1 && held_ms >= 5000 {
            let _ = Effect::ChildLock(!self.settings().child_lock).apply(&mut self.ctl);
            return true;
        }
        if self.settings().child_lock || key > 1 || self.io.motor.open {
            return false;
        }
        if self.io.board().key_layout == KeyLayout::Combined && key == 0 && held_ms >= 2000 {
            self.power(false);
            return true;
        }
        if held_ms >= 2000 {
            return false;
        }
        if key == 0 && !self.settings().power {
            self.io.motor.stalled = false;
            self.power(true);
        } else if self.io.board().key_layout == KeyLayout::Combined {
            if key == 0 {
                self.cycle_mode()
            } else if self.has_display() {
                let brightness = match self.settings().brightness {
                    8 => 3,
                    3 => 0,
                    _ => 8,
                };
                let _ = self.ctl.apply(Request::SetBrightness(brightness));
            } else {
                return false;
            }
        } else if key == 0 {
            self.power(false);
        } else if self.settings().power {
            if self.io.board().key_layout == KeyLayout::ModeWithWake
                && self.has_display()
                && self.settings().brightness == 0
                && !self.io.panel.wake_display
            {
                self.io.panel.wake_display = true;
            } else {
                self.cycle_mode();
            }
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miot_session::{Properties, Value};
    use purifier_boards::{MB4, MB4A, RMB1};
    use purifier_core::Setting;

    #[test]
    fn only_the_accepted_field_preempts_boot_settings() {
        for board in [&MB4, &MB4A, &RMB1] {
            let mut unit = Appliance::with_segments(board);
            unit.downlink(50);
            assert_eq!(unit.read_numeric(2, 1), Ok(Value::Bool(false)));
            assert!(unit.write_numeric(2, 4, Value::Int(99)).is_err());
            unit.sample_keys(0, [true, false]);
            unit.sample_keys(20, [false; 2]);
            assert!(unit.can_restore_setting(Setting::Mode));
            assert!(unit.can_restore_setting(Setting::Power));
            unit.write_numeric(2, 4, Value::Int(0)).unwrap();
            assert!(!unit.can_restore_setting(Setting::Mode));
            assert!(unit.can_restore_setting(Setting::Buzzer));
            let favorite = if unit.indexed() { (9, 11) } else { (9, 3) };
            assert!(unit.can_restore_setting(Setting::Favorite));

            let mut local = Appliance::with_segments(board);
            local.sample_keys(0, [true, false]);
            local.sample_keys(40, [false; 2]);
            assert!(!local.can_restore_setting(Setting::Power));
            assert!(local.can_restore_setting(Setting::Mode));
            assert!(local.can_restore_setting(Setting::Buzzer));
            let current = local.read_numeric(favorite.0, favorite.1).unwrap();
            local
                .write_numeric(favorite.0, favorite.1, current)
                .unwrap();
            assert!(!local.can_restore_setting(Setting::Favorite));
            assert!(local.can_restore_setting(Setting::Mode));
        }
        let mut unit = Appliance::with_segments(&RMB1);
        unit.action(4, 1).unwrap();
        assert!(unit.can_restore_setting(Setting::Mode));
        unit.action(9, 1).unwrap();
        assert!(!unit.can_restore_setting(Setting::Mode));
        assert!(unit.can_restore_unit());
        unit.write_numeric(14, 1, Value::Int(1)).unwrap();
        assert!(!unit.can_restore_unit());
        assert!(unit.can_restore_setting(Setting::Brightness));
        assert!(unit.can_restore_setting(Setting::ChildLock));
    }
}
