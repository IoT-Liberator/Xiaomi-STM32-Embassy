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
    pub fn sample_keys(&mut self, now_ms: u64, down: [bool; 2]) {
        for (index, pressed) in down.into_iter().enumerate() {
            if pressed {
                if self.io.open {
                    self.io.keys[index] = Press::Cancelled;
                } else if matches!(self.io.keys[index], Press::Released) {
                    self.io.keys[index] = Press::Held(now_ms);
                }
            } else if let Press::Held(start) =
                core::mem::replace(&mut self.io.keys[index], Press::Released)
            {
                let elapsed = now_ms.saturating_sub(start);
                if elapsed >= 30 {
                    self.release(index, elapsed);
                }
            }
        }
    }

    /// Apply a debounced key release in board order. The first 3C combines
    /// power and mode. Only the later 3C toggled lock with a five-second hold.
    pub fn release(&mut self, key: usize, held_ms: u64) {
        if self.io.board.key_layout == KeyLayout::ModeWithLock && key == 1 && held_ms >= 5000 {
            let _ = self
                .ctl
                .apply(Request::SetChildLock(!self.settings().child_lock));
            return;
        }
        if self.settings().child_lock || key > 1 || self.io.open {
            return;
        }
        if self.io.board.key_layout == KeyLayout::Combined && key == 0 && held_ms >= 2000 {
            self.power(false);
            return;
        }
        if held_ms >= 2000 {
            return;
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
        }
    }
}
