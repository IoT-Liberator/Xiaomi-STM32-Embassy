//! Two independent press clocks use the same Press tracker as the OLED
//! controls. Products map taps and holds in products/purifier/segment_keys.rs.
//! An accepted action can request a tone. The output owner applies mute.
use super::{Appliance, Numeric, Request};
use purifier_core::panel::{Effect, Event, Press};
use purifier_profiles::segment_keys::{Hold, Tap};

impl Appliance<Numeric> {
    /// Sample after checking the contact and the retained stall latch. A press
    /// spanning a stop cannot count as a fresh acknowledgement after closure.
    pub fn sample_keys(&mut self, now_ms: u64, down: [bool; 2]) -> bool {
        let layout = self.io.board().key_layout;
        if down == [true, true] && layout.cancel_locked_overlap() && self.settings().child_lock {
            self.io.panel.keys = [Press::Cancelled; 2];
            return false;
        }
        let mut accepted = false;
        for (index, pressed) in down.into_iter().enumerate() {
            if pressed && self.io.motor.open {
                self.io.panel.keys[index] = Press::Cancelled;
            }
            match self.io.panel.keys[index].sample(None, u8::from(pressed), now_ms) {
                Some(Event::Held(elapsed))
                    if self.settings().child_lock
                        && let Some(key) = layout.key(index)
                        && let Hold::UnlockWhileHeldAlone(ms) = key.hold
                        && elapsed >= u64::from(ms) =>
                {
                    self.io.panel.keys[index] = Press::Cancelled;
                    let _ = Effect::ChildLock(false).apply(&mut self.ctl);
                    accepted = true;
                }
                Some(Event::Released { elapsed, .. }) => accepted |= self.release(index, elapsed),
                _ => {}
            }
        }
        accepted
    }

    /// Resolve one release, including a lock toggle that may be used when
    /// locked. The independent held-only unlock cannot fire here.
    pub fn release(&mut self, index: usize, held_ms: u64) -> bool {
        let layout = self.io.board().key_layout;
        let Some(key) = layout.key(index) else {
            return false;
        };
        if held_ms < u64::from(layout.min_tap_ms) || self.io.motor.open {
            return false;
        }
        if let Hold::ToggleLockOnRelease(ms) = key.hold
            && held_ms >= u64::from(ms)
        {
            let _ = Effect::ChildLock(!self.settings().child_lock).apply(&mut self.ctl);
            return true;
        }
        if self.settings().child_lock {
            return false;
        }
        if held_ms >= u64::from(layout.tap_end_ms) {
            if key.hold != Hold::PowerOff {
                return false;
            }
            self.power(false);
            return true;
        }
        let settings = self.settings();
        match key.tap {
            Tap::Power | Tap::StartOrAdvance if !settings.power => {
                self.io.motor.stalled = false;
                self.power(true);
            }
            Tap::Power => self.power(false),
            Tap::Brightness => {
                let Some(panel) = self.io.board().panel else {
                    return false;
                };
                let brightness = panel.intensity.next(settings.brightness);
                let _ = self.ctl.apply(Request::SetBrightness(brightness));
            }
            Tap::WakeOrAdvance
                if settings.power
                    && self.has_display()
                    && settings.brightness == 0
                    && !self.io.panel.wake_display =>
            {
                self.io.panel.wake_display = true;
            }
            Tap::StartOrAdvance | Tap::Advance | Tap::WakeOrAdvance if settings.power => {
                self.cycle_mode()
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miot_session::{Properties, Value};
    use purifier_boards::fixtures::{MB4, MB4A, RMB1};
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
