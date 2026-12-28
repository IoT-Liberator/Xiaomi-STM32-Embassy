//! Rows of model_expectations.md: what charges or lights the air, and the lights of the panel.

use crate::harness::image::reference_board_id;
use crate::harness::unit::{both, MiioLink, Setup, Slot, Transfer, Unit};

impl Unit {
    /// The pin is high.
    fn level(&mut self, pin: (u8, u8)) -> bool {
        both!(self, b => b.mcu.sys.p.f4.level(pin.0, pin.1))
    }
    /// Full brightness and none, as this model counts.
    fn brightness(&self) -> [&'static str; 2] {
        if matches!(self.id, "mb3" | "za1") {
            ["0", "2"]
        } else {
            ["2", "0"]
        }
    }
    /// Duty of the channels that show the air.
    fn air_light(&self) -> Vec<f64> {
        match &self.board {
            Slot(s) => s.b.leds.iter().map(|l| l.borrow().duty()).collect(),
            Transfer(s) => {
                s.b.indicators
                    .iter()
                    .take(3)
                    .map(|l| l.borrow().duty())
                    .collect()
            }
        }
    }
    /// Duty of the keys' light, where the board has one.
    fn key_light(&self) -> Option<f64> {
        match &self.board {
            Slot(_) => None,
            Transfer(s) => s.b.indicators.get(3).map(|l| l.borrow().duty()),
        }
    }
    /// An output that charges the air: with the unit and its setting, and with
    /// nothing else.
    fn follows(pin: (u8, u8), setting: (u32, u32)) -> bool {
        let mut u = Self::silent(Setup::default());
        for _ in 0..700 {
            u.run(5);
            assert!(!u.level(pin), "on during the start");
        }
        if !u.keeps(setting, "false") {
            return false;
        }
        u.on();
        assert!(!u.level(pin), "on although switched off");
        u.run(3000);
        // Started with the unit on and the setting off: never a pulse.
        let stored = both!(u, b => b.ee.borrow().memory.clone());
        let mut again = Self::silent(Setup::default());
        both!(again, b => b.ee.borrow_mut().memory = stored);
        for _ in 0..2000 {
            again.run(5);
            assert!(!again.level(pin), "a pulse although stored as off");
        }
        let power = again.ids().power;
        assert_eq!(
            again.get(power.0, power.1),
            "true",
            "the settings were not read"
        );
        // On and off with the setting.
        let works = u.keeps(setting, "true") && {
            u.run(100);
            u.level(pin)
        };
        // An open door wins at once, and closing it switches nothing on.
        u.door(true);
        u.run(1);
        assert!(!u.level(pin), "on behind an open door");
        for _ in 0..400 {
            u.run(5);
            assert!(!u.level(pin), "on behind an open door");
        }
        u.door(false);
        u.run(3000);
        assert!(!u.level(pin), "on after the door was closed");
        u.on();
        assert!(u.level(pin));
        u.set(power.0, power.1, "false");
        u.run(100);
        assert!(!u.level(pin), "on with the unit off");
        u.on();
        u.host().queue.push_back("down update_fw".into());
        u.run(300);
        assert!(!u.level(pin), "on during an update");
        // A fresh unit, since the preceding one has handed over for an update.
        let mut u = Self::silent(Setup::default());
        u.run(3500);
        u.keeps(setting, "true");
        u.on();
        assert!(u.level(pin));
        // A motor that does not turn stops them, too.
        both!(u, b => b.fan.borrow_mut().stalled = true);
        u.run(60_000);
        assert!(!u.level(pin), "on with a stopped fan");
        both!(u, b => b.fan.borrow_mut().stalled = false);
        u.set(power.0, power.1, "false");
        u.on();
        assert!(!u.level(pin), "a host power cycle cleared the fault");
        works
    }
}

/// Ionizer, on Elite its plasma stage.
pub fn ionizer() -> bool {
    Unit::follows(
        if reference_board_id() == "meb1" {
            (2, 11)
        } else {
            (2, 13)
        },
        (2, 6),
    )
}

/// UV lamp.
pub fn uv_lamp() -> bool {
    Unit::follows((1, 3), (2, 7))
}

/// Light for the air quality.
pub fn light_for_the_air_quality() -> bool {
    let mut u = Unit::new(Setup::default());
    let light = u.ids().light;
    let bright = u.brightness()[0];
    assert!(u.keeps(light, bright));
    both!(u, b => b.pms.borrow_mut().pm25 = 200);
    u.on();
    u.run(8000);
    let bad = u.air_light();
    both!(u, b => b.pms.borrow_mut().pm25 = 5);
    u.run(8000);
    let good = u.air_light();
    let power = u.ids().power;
    u.set(power.0, power.1, "false");
    u.run(500);
    let off = u.air_light();
    bad != good
        && [&bad, &good].iter().all(|d| d.iter().any(|d| *d > 0.0))
        && off.iter().all(|d| *d == 0.0)
}

/// Light behind the keys.
pub fn light_behind_the_keys() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    u.key_light().is_some_and(|on| {
        let light = u.ids().light;
        let dark = u.brightness()[1];
        u.keeps(light, dark) && {
            u.run(500);
            u.key_light().is_some_and(|dark| dark > 0.0 && dark < on)
        }
    })
}
