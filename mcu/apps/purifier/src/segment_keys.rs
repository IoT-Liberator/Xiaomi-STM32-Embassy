//! Debounced releases on the two-key segment panels, including the combined
//! 3C power/mode key. The mode sequence itself belongs to purifier_core::panel.
//! In lib.rs, `Appliance<SegmentPanel>::power` checks the contact and stall latch
//! before submitting SetPower. Its clock_hz reads the shared controller demand.
use super::{Appliance, Request, SegmentPanel};
use purifier_boards::KeyLayout;
/// A held key remains cancelled until it is physically released.
#[derive(Clone, Copy)]
pub(super) enum Press {
    Released,
    Held(u64),
    Cancelled,
}

impl Appliance<SegmentPanel> {
    pub(super) fn cycle_mode(&mut self) {
        for request in purifier_core::panel::next_mode_for(&self.ctl).requests() {
            let _ = self.ctl.apply(request);
        }
    }

    /// Sample after checking the contact and feedback. A press spanning
    /// a stop cannot count as a fresh acknowledgement, even after closure.
    pub fn sample_keys(&mut self, now_ms: u64, down: [bool; 2]) -> bool {
        // A two-key gesture must not become an unlock when Power is
        // released first. Require a new Mode edge after any such overlap.
        if down == [true, true]
            && self.io.board.key_layout == KeyLayout::ModeWithWake
            && self.settings().child_lock
        {
            self.io.keys = [Press::Cancelled; 2];
            return false;
        }
        let mut accepted = false;
        for (index, pressed) in down.into_iter().enumerate() {
            if pressed {
                if self.io.open {
                    self.io.keys[index] = Press::Cancelled;
                } else if matches!(self.io.keys[index], Press::Released) {
                    self.io.keys[index] = Press::Held(now_ms);
                }
                // On the wake-first panel Mode alone unlocks while held.
                // Consume this press before scanning another edge. It cannot
                // count as a mode change or acknowledge a motor inhibit.
                if index == 1
                    && !down[0]
                    && self.io.board.key_layout == KeyLayout::ModeWithWake
                    && self.settings().child_lock
                    && let Press::Held(start) = self.io.keys[index]
                    && now_ms.saturating_sub(start) >= 7000
                {
                    self.io.keys[index] = Press::Cancelled;
                    self.io.input_started = true;
                    let _ = self.ctl.apply(Request::SetChildLock(false));
                    accepted = true;
                }
            } else if let Press::Held(start) =
                core::mem::replace(&mut self.io.keys[index], Press::Released)
            {
                let elapsed = now_ms.saturating_sub(start);
                if elapsed >= 30 {
                    accepted |= self.release(index, elapsed);
                }
            }
        }
        accepted && self.settings().buzzer
    }

    /// Apply a debounced key release in board order. The first 3C combines
    /// power and mode. Only the later 3C toggled lock with a five-second hold.
    pub fn release(&mut self, key: usize, held_ms: u64) -> bool {
        if self.io.board.key_layout == KeyLayout::ModeWithLock && key == 1 && held_ms >= 5000 {
            self.io.input_started = true;
            let _ = self
                .ctl
                .apply(Request::SetChildLock(!self.settings().child_lock));
            return true;
        }
        if self.settings().child_lock || key > 1 || self.io.open {
            return false;
        }
        if self.io.board.key_layout == KeyLayout::Combined && key == 0 && held_ms >= 2000 {
            self.io.input_started = true;
            self.power(false);
            return true;
        }
        if held_ms >= 2000 {
            return false;
        }
        if key == 0 && !self.settings().power {
            self.io.stalled = false;
            self.power(true);
        } else if self.io.board.key_layout == KeyLayout::Combined {
            if key == 0 {
                self.cycle_mode()
            } else {
                let brightness = match self.settings().brightness {
                    8 => 3,
                    3 => 0,
                    _ => 8,
                };
                let _ = self.ctl.apply(Request::SetBrightness(brightness));
            }
        } else if key == 0 {
            self.power(false);
        } else if self.settings().power {
            if self.io.board.key_layout == KeyLayout::ModeWithWake
                && self.settings().brightness == 0
                && !self.io.wake_display
            {
                self.io.wake_display = true;
            } else {
                self.cycle_mode();
            }
        } else {
            return false;
        }
        self.io.input_started = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miot_session::{Properties, Value};
    use purifier_boards::{MB4, MB4A, RMB1};

    #[test]
    fn only_a_real_key_or_accepted_command_preempts_boot_settings() {
        for board in [&MB4, &MB4A, &RMB1] {
            let mut unit = Appliance::with_segments(board);
            unit.downlink(50);
            assert_eq!(unit.read_numeric(2, 1), Ok(Value::Bool(false)));
            assert!(unit.write_numeric(2, 4, Value::Int(99)).is_err());
            unit.sample_keys(0, [true, false]);
            unit.sample_keys(20, [false; 2]);
            assert!(unit.can_restore_settings());
            unit.write_numeric(2, 4, Value::Int(0)).unwrap();
            assert!(!unit.can_restore_settings());
            let mut local = Appliance::with_segments(board);
            local.sample_keys(0, [true, false]);
            local.sample_keys(40, [false; 2]);
            assert!(!local.can_restore_settings());
        }
        let mut unit = Appliance::with_segments(&RMB1);
        unit.action(9, 1).unwrap();
        assert!(!unit.can_restore_settings());
    }
}
