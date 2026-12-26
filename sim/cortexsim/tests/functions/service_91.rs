//! Rows of docs/FUNCTIONS.md: the model line and what service 91 adds for our companion
//! (docs/MIIO_EXTENSIONS.md), but for its curves.

use crate::harness::any_board::{MiioLink, Other, Setup, ThreeH, Unit, both};
use crate::harness::is_version;

impl Unit {
    fn frame(&mut self) -> Vec<u8> {
        match &mut self.board {
            ThreeH(s) => s.b.oled.borrow().ram_frame(96),
            Other(s) => s.b.display.frame(),
        }
    }
    /// Whether the display ever shows something else than now within `ms`.
    fn picture_changes(&mut self, ms: u64) -> bool {
        let before = self.frame();
        (0..ms / 100).any(|_| {
            self.run(100);
            self.frame() != before
        })
    }
}

/// Model line on request, in every state.
pub fn model_line() -> bool {
    // Before the start sequence is through, running, off, after a fault.
    let mut u = Unit::silent(Setup::default());
    let family = if matches!(u.id, "mb3" | "za1") { "airpurifier" } else { "airp" };
    let model = format!("zhimi.{family}.{}", u.id);
    let answers = |u: &mut Unit| {
        let line = format!("model {model}");
        let n = u.host().lines_since(&line, 0).len();
        u.host().queue.push_back("down MIIO_model_req".into());
        (0..100).any(|_| {
            u.run(20);
            u.host().lines_since(&line, 0).len() > n
        })
    };
    let mut all = answers(&mut u);
    u.run(3500);
    u.on();
    all &= answers(&mut u);
    let power = u.ids().power;
    u.set(power.0, power.1, "false");
    all &= answers(&mut u);
    u.on();
    both!(u, b => b.fan.borrow_mut().stalled = true);
    u.run(48_000);
    assert_ne!(u.get(91, 3).parse::<u32>().unwrap() & 3, 0, "no motor fault");
    all && answers(&mut u)
}

/// `91:2` capabilities.
pub fn capabilities() -> bool {
    let mut u = Unit::new(Setup::default());
    u.get(91, 2).parse::<u32>().is_ok_and(|v| v & 97 == 97)
}

/// `91:3` sensor fault, raised and cleared.
pub fn sensor_fault() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let bit = |u: &mut Unit| u.get(91, 3).parse::<u32>().unwrap() & 4;
    assert_eq!(bit(&mut u), 0);
    both!(u, b => b.pms.borrow_mut().enabled = false);
    u.run(20_000);
    let raised = bit(&mut u) == 4;
    both!(u, b => b.pms.borrow_mut().enabled = true);
    u.run(3000);
    raised && bit(&mut u) == 0
}

/// `91:3` storage fault.
pub fn storage_fault() -> bool {
    let mut u = Unit::new(Setup { noisy_storage: true, ..Default::default() });
    u.run(8000);
    u.get(91, 3).parse::<u32>().unwrap() & 32 != 0
}

/// `91:4` running program.
pub fn running_program() -> bool {
    let mut u = Unit::new(Setup::default());
    let v = u.get(91, 4);
    v.trim_matches('"').split_once(',').is_some_and(|(len, crc)| len.parse::<u32>().is_ok() && crc.len() == 8)
}

/// `91:5` version and build.
pub fn version_and_build() -> bool {
    let mut u = Unit::new(Setup::default());
    is_version(&u.get(91, 5))
}

/// `91:6` controller ID.
pub fn controller_id() -> bool {
    let mut u = Unit::new(Setup::default());
    u.get(91, 6).len() == 26
}

/// `91:7` cause of the last start.
pub fn cause_of_the_last_start() -> bool {
    let mut u = Unit::new(Setup::default());
    u.get(91, 7).starts_with("\"0,")
}

/// `91:7` where the last run stopped.
pub fn where_the_last_run_stopped() -> bool {
    let mut u = Unit::new(Setup::default());
    let v = u.get(91, 7);
    v.starts_with('"') && !v.contains('-')
}

/// `91:10`, `91:11` PM1.0 and PM10.
pub fn pm1_and_pm10() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    (u.get(91, 10), u.get(91, 11)) == ("7".into(), "91".into())
}

/// `91:12` fan of the particle sensor.
pub fn fan_of_the_particle_sensor() -> bool {
    let mut u = Unit::new(Setup { sensor: Some(0x42), ..Default::default() });
    u.on();
    u.get(91, 12) == "640"
}

/// `91:13` serial number of the particle sensor.
pub fn serial_number_of_the_particle_sensor() -> bool {
    let mut u = Unit::new(Setup { sensor: Some(0x43), ..Default::default() });
    u.on();
    u.get(91, 13) == "\"00000001000200030004\""
}

/// `91:14` kind of particle sensor.
pub fn kind_of_particle_sensor() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    u.get(91, 14) == "\"H44\""
}

/// `91:20` pairing code on the display.
pub fn pairing_code() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    u.accepts(91, 20, "\"60,00000000000,TEST\"") && u.picture_changes(2000)
}

/// `91:20` time left of a pairing window.
pub fn time_left_to_pair() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    u.accepts(91, 20, "\"60\"") && u.picture_changes(2000)
}

/// `91:21` identify on the display.
pub fn identify_on_the_display() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    // DMA can finish before the host sees the acknowledgement. The identify
    // image stays in display RAM while the panel itself switches off and on.
    let before = u.frame();
    if !u.accepts(91, 21, "3") {
        return false;
    }
    let lit = |u: &Unit| match &u.board {
        ThreeH(s) => s.b.oled.borrow().on,
        Other(s) => s.b.display.on(),
    };
    let mut previous = lit(&u);
    let mut changes = 0;
    let mut picture = false;
    for _ in 0..20 {
        u.run(100);
        let on = lit(&u);
        if on != previous {
            changes += 1;
            previous = on;
        }
        picture |= on && u.frame() != before;
    }
    picture && changes >= 2
}

/// `91:21` identify with a sound.
pub fn identify_with_a_sound() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    assert!(!u.sounds(500), "a sound without a cause");
    u.accepts(91, 21, "3") && u.sounds(500)
}

/// `91:33` settings on a condition.
pub fn settings_on_a_condition() -> bool {
    let mut u = Unit::new(Setup::default());
    let power = u.ids().power;
    let done = (0..8).any(|gen_| u.accepts(91, 33, &format!("\"{gen_},1,1\"")));
    done && u.get(power.0, power.1) == "true" && !u.accepts(91, 33, "\"999,0,-\"")
}
