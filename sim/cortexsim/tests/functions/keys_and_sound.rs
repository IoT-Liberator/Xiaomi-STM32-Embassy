//! Rows of model_expectations.md: what a key does, sounds and reports.

use crate::harness::unit::{MiioLink, Transfer, Setup, Slot, Unit};

impl Unit {
    /// The power key, or the button of the 3H, goes down or up.
    fn key(&mut self, down: bool) {
        match &mut self.board {
            Slot(s) => s.b.set_button(down),
            Transfer(s) if s.b.touch.is_some() => s.b.set_touch(u8::from(down)),
            Transfer(s) => s.b.set_key(0, down),
        }
    }
    /// Hold the pair of keys that resets, for `ms`. The lines sent since.
    fn hold_pair(&mut self, ms: u64) -> Vec<String> {
        let from = self.host().lines.len();
        for down in [true, false] {
            match &mut self.board {
                Slot(s) => {
                    s.b.set_touch(down);
                    s.b.set_button(down);
                }
                Transfer(s) if s.b.touch.is_some() => s.b.set_touch(if down { 6 } else { 0 }),
                Transfer(s) => {
                    s.b.set_key(0, down);
                    s.b.set_key(1, down);
                }
            }
            self.run(if down { ms } else { 1500 });
        }
        self.host().lines[from..].iter().map(|l| l.1.clone()).collect()
    }
    /// Press it for 200 ms: whether that gives a sound.
    fn press_sounds(&mut self) -> bool {
        self.key(true);
        let down = self.sounds(200);
        self.key(false);
        self.sounds(500) || down
    }
}

/// Sound for a key.
pub fn sound_for_a_key() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    let on = u.press_sounds();
    u.run(3000);
    let sound = u.ids().sound;
    assert!(u.keeps(sound, "false"));
    u.run(3000);
    on && !u.press_sounds()
}

/// A change at a key reported to the host.
pub fn change_at_a_key_reported() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    // The key switches the unit on, on the 3H it dims the display.
    let (s, p) = if u.id == "mb3" { (6, 1) } else { u.ids().power };
    let from = u.host().lines.len();
    u.press_sounds();
    u.run(2000);
    let report = format!(" {s} {p} {}", u.get(s, p));
    let lines = &u.host().lines[from..];
    lines.iter().any(|l| l.1.starts_with("properties_changed") && format!("{} ", l.1).contains(&format!("{report} ")))
}

/// Two keys held: pairing with our companion, factory reset at 15 s.
pub fn two_keys_held() -> bool {
    let sent = |lines: &[String], line: &str| lines.iter().any(|l| l == line);
    let mut u = Unit::new(Setup::default());
    let sound = u.ids().sound;
    assert!(u.keeps(sound, "false"));
    // The Elite's original wants ten seconds, the others less than seven.
    let short = if u.id == "meb1" { 10_500 } else { 8000 };
    let before_pairing = if u.id == "meb1" { 8000 } else { 4000 };
    for ms in [before_pairing, short] {
        let lines = u.hold_pair(ms);
        assert!(!sent(&lines, "restore"), "restore after {ms} ms");
        assert_eq!(sent(&lines, "event_occured 91 1"), ms == short, "{ms} ms: {lines:?}");
    }
    assert_eq!(u.get(sound.0, sound.1), "false");
    u.run(3000);
    let lines = u.hold_pair(15_500);
    let reset = sent(&lines, "restore") && u.get(sound.0, sound.1) == "true";
    // A companion that has just started may be ours.
    let mut unknown = Unit::silent(Setup::default());
    unknown.run(5000);
    let lines = unknown.hold_pair(short);
    assert!(!sent(&lines, "restore"), "restore to an unknown companion");
    // An original one gets it as from the original firmware.
    let mut plain = Unit::silent(Setup::default());
    plain.run(36_000);
    let lines = plain.hold_pair(short);
    reset && sent(&lines, "restore")
}
