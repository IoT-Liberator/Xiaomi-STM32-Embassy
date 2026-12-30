//! Rows of model_expectations.md: the settings the unit keeps and the readings it gives to every
//! host, original or ours.

use crate::harness::unit::{both, MiioLink, Setup, Unit};

/// Use of the filter on its tag, whichever way the board holds its reader.
trait Tagged {
    fn seconds(&self) -> u32;
}
impl Tagged for std::rc::Rc<std::cell::RefCell<cortexsim_purifier::devices::Clrc663>> {
    fn seconds(&self) -> u32 {
        self.borrow()
            .tag
            .as_ref()
            .map_or(0, |t| u32::from_le_bytes(t.pages[8]))
    }
}
impl<T: Tagged> Tagged for Option<T> {
    fn seconds(&self) -> u32 {
        self.as_ref().map_or(0, Tagged::seconds)
    }
}
fn tag_use(reader: &impl Tagged) -> u32 {
    reader.seconds()
}

/// Settings: power, mode, favorite, lock, sound, brightness.
pub fn settings() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let i = u.ids();
    u.keeps(i.mode, "1")
        && u.keeps(i.mode, "2")
        && u.keeps(i.favorite, "5")
        && u.keeps(i.lock, "true")
        && u.keeps(i.lock, "false")
        && u.keeps(i.sound, "false")
        && u.keeps(i.light, "1")
        && u.keeps(i.power, "false")
}

/// PM2.5, temperature, humidity.
pub fn particles_and_climate() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let i = u.ids();
    u.number(i.pm25) == Some(60.0)
        && u.number(i.temperature).is_some()
        && u.number(i.humidity).is_some()
}

/// Motor speed.
pub fn motor_speed() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let rpm = u.ids().rpm;
    u.number(rpm).is_some_and(|v| v > 200.0)
}

/// Filter life and hours.
pub fn filter_life_and_hours() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let i = u.ids();
    u.number(i.life).is_some() && u.number(i.hours).is_some()
}

/// Used filter hours, set and reset by the host.
pub fn used_filter_hours() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let hours = u.ids().hours;
    let set = u.expected().set_filter_hours;
    for h in [100u32, 0] {
        if !u.accepts(set.0, set.1, &h.to_string()) {
            return false;
        }
        u.run(4000);
        if u.number(hours) != Some(f64::from(h)) {
            return false;
        }
        // It is on the tag, in seconds, and the seconds since may be too.
        let tag = both!(u, b => tag_use(&b.rfid));
        assert!(
            tag >= h * 3600 && tag < h * 3600 + 60,
            "{h} h: the tag has {tag} s"
        );
    }
    true
}

/// Cleaned air and mean PM2.5.
pub fn cleaned_air_and_mean_pm25() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let [air, mean] = u.expected().cleaned_air;
    let before = u.get(air.0, air.1);
    u.run(310_000);
    let after = u.get(air.0, air.1);
    let ran = after
        .parse::<i64>()
        .is_ok_and(|a| a > before.parse::<i64>().unwrap_or(-1));
    u.run(300_000);
    let mean = u.number(mean);
    // The simulated memory starts empty, at -1: the first sample is lost.
    ran && mean.is_some_and(|m| (59.0..=120.0).contains(&m))
}
