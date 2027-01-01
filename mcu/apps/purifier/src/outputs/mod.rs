//! Sensor power, lights and running statistics for the buffered control pass.
//! The motor interrupt applies drive through `../motor/outputs.rs`.
mod account;
mod lights;
mod particles;
pub(crate) use account::Account;
pub use account::Stats;
pub(crate) use lights::{LAMPS, lights};
pub(crate) use particles::SensorPower;
#[cfg(test)]
use purifier_profiles::Model;
use purifier_profiles::tone::Tone;

/// Electrical outputs of one pass. Boards without them ignore these.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outputs {
    /// The particle sensor may run. Low puts it to sleep.
    pub sensor: bool,
    /// Second motor output. Low after the upper lid has switched the unit off.
    pub rail: bool,
    /// Duty of the lights in percent, in the order of the board.
    pub lights: [u8; LAMPS],
    /// Bytes for the particle sensor.
    pub ask: Option<particle_diagnostics::Packet>,
    /// The ionizer, on Elite its plasma stage.
    pub ionizer: bool,
    /// UV lamp of the Elite.
    pub uv: bool,
    /// A tone that starts now.
    pub tone: Option<Tone>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Appliance, Feedback};

    #[test]
    fn the_sensor_follows_the_unit_and_wakes_now_and_then() {
        let mut s = SensorPower::new(
            crate::model::outputs(Model::Vb4.expect_buffered()).sensor,
            500,
        );
        assert!(s.step(4999, false, true));
        assert!(!s.step(5000, false, true));
        assert!(!s.step(604_999, false, true));
        assert!(s.step(605_000, false, true));
        assert!(s.step(612_999, false, true));
        assert!(!s.step(613_000, false, true));
        // On: at once, and for as long as the display is lit.
        assert!(s.step(700_000, true, true));
        assert!(s.step(9_000_000, true, true));
        assert!(s.awaited(714_000) && !s.awaited(713_999));
        // Dark: two minutes asleep, eight seconds awake.
        assert!(s.step(9_000_001, true, false));
        assert!(!s.step(9_001_001, true, false));
        assert!(!s.step(9_121_000, true, false));
        assert!(s.step(9_121_001, true, false));
        // Off again.
        assert!(!s.step(9_129_001, false, true));
        assert!(!s.awaited(u64::MAX));
        assert!(s.step(9_130_000, true, false), "power on wakes it");
    }

    #[test]
    fn two_silent_wakes_mark_the_sensor_dead_and_a_frame_clears_it() {
        let mut s = SensorPower::new(
            crate::model::outputs(Model::Vb4.expect_buffered()).sensor,
            0,
        );
        s.step(0, true, true);
        s.frame();
        // Dark from here on: asleep after a second, awake 8 s in 128.
        let mut now = 1000;
        let mut wake = |s: &mut SensorPower, frame: bool| {
            while s.step(now, true, false) {
                now += 100;
            }
            while !s.step(now, true, false) {
                now += 100;
            }
            if frame {
                s.frame();
            }
        };
        wake(&mut s, true);
        wake(&mut s, false);
        assert!(!s.dead());
        wake(&mut s, false);
        assert!(!s.dead(), "one silent wake");
        wake(&mut s, false);
        assert!(s.dead());
        s.frame();
        assert!(!s.dead());
    }

    #[test]
    fn the_lights_need_power_brightness_and_a_reading() {
        const MB3: purifier_profiles::BufferedModel =
            purifier_profiles::Model::Mb3.expect_buffered();
        const MB5: purifier_profiles::BufferedModel =
            purifier_profiles::Model::Mb5.expect_buffered();
        const MEB1: purifier_profiles::BufferedModel =
            purifier_profiles::Model::Meb1.expect_buffered();
        const VB4: purifier_profiles::BufferedModel =
            purifier_profiles::Model::Vb4.expect_buffered();
        const ZA1: purifier_profiles::BufferedModel =
            purifier_profiles::Model::Za1.expect_buffered();
        for (model, band, bright, dim) in [
            (MB3, 0, [10, 0, 0, 0, 0], [3, 0, 0, 0, 0]),
            (MB3, 2, [0, 10, 0, 0, 0], [0, 3, 0, 0, 0]),
            (MB3, 4, [0, 0, 10, 0, 0], [0, 0, 3, 0, 0]),
            (MB5, 1, [6, 9, 0, 0, 0], [2, 3, 0, 0, 0]),
            (VB4, 5, [0, 7, 0, 0, 0], [0, 3, 0, 0, 0]),
            (MEB1, 0, [0, 0, 70, 100, 100], [0, 0, 14, 10, 10]),
            (MEB1, 1, [100, 50, 40, 100, 100], [20, 10, 8, 10, 10]),
            (MEB1, 2, [100, 15, 5, 100, 100], [20, 3, 1, 10, 10]),
            (MEB1, 4, [0, 100, 0, 100, 100], [0, 20, 0, 10, 10]),
            (ZA1, 1, [30, 0, 0, 70, 0], [15, 0, 0, 50, 0]),
            (ZA1, 2, [0, 30, 0, 70, 0], [0, 15, 0, 50, 0]),
            (ZA1, 5, [0, 0, 30, 70, 0], [0, 0, 15, 50, 0]),
        ] {
            let layout = crate::model::outputs(model).indicators.unwrap();
            assert_eq!(
                lights(layout, true, 2, Some(band), false),
                bright,
                "{model:?}"
            );
            assert_eq!(lights(layout, true, 1, Some(band), false), dim, "{model:?}");
        }
        // Display dark, no reading, off: at most the keys glow.
        for (model, dark, none, off) in [
            (MB3, [0; 5], [0; 5], [0; 5]),
            (VB4, [0; 5], [0; 5], [0; 5]),
            (
                MEB1,
                [0, 0, 0, 10, 10],
                [0, 0, 0, 100, 100],
                [0, 0, 0, 0, 10],
            ),
            (ZA1, [0, 0, 0, 10, 0], [0, 0, 0, 70, 0], [0, 0, 0, 10, 0]),
        ] {
            let layout = crate::model::outputs(model).indicators.unwrap();
            assert_eq!(lights(layout, true, 0, Some(1), false), dark);
            assert_eq!(lights(layout, true, 2, None, false), none);
            assert_eq!(lights(layout, false, 2, Some(1), false), off);
        }
    }

    #[test]
    fn early_key_chirps_once_before_settings_are_ready() {
        for model in [
            Model::Mb3.expect_buffered(),
            Model::Meb1.expect_buffered(),
            Model::Mb5.expect_buffered(),
            Model::Vb4.expect_buffered(),
            Model::Za1.expect_buffered(),
        ] {
            let mut app = Appliance::new(model, Default::default(), 0);
            app.key_pressed();
            let first = app.control(10, 0, Feedback::default());
            assert_eq!(first.outputs.tone, Some(Tone::Key), "{model:?}");
            assert!(first.speed.is_none());
            assert_eq!(app.control(15, 0, Feedback::default()).outputs.tone, None);
        }
    }

    #[test]
    fn elite_and_smartmi_run_their_sensor_with_the_unit() {
        let mut elite = SensorPower::new(
            crate::model::outputs(Model::Meb1.expect_buffered()).sensor,
            0,
        );
        assert!(!elite.step(0, false, true));
        assert!(elite.step(10, true, false));
        assert!(!elite.awaited(14_009) && elite.awaited(14_010));
        assert!(!elite.step(20_000, false, true) && !elite.awaited(60_000));
        let mut smartmi = SensorPower::new(
            crate::model::outputs(Model::Za1.expect_buffered()).sensor,
            0,
        );
        assert!(smartmi.step(1990, false, true) && !smartmi.step(2000, false, true));
        assert!(smartmi.step(5000, true, true) && smartmi.step(6000, false, true));
        assert!(smartmi.step(7990, false, true) && !smartmi.step(8000, false, true));
        assert!(!smartmi.step(2_000_000, false, true));
    }

    #[test]
    fn the_elites_motor_has_its_supply_before_the_clock() {
        let mut m = purifier_profiles::motor::Supply::default();
        assert_eq!(m.step(0, false, false), (false, true, false));
        assert_eq!(m.step(10, true, false), (true, true, false));
        assert_eq!(m.step(310, true, false), (true, true, true));
        // An open contact takes the release, not the supply.
        assert_eq!(m.step(400, false, true), (true, false, true));
        assert_eq!(m.step(500, false, false), (true, false, true));
        assert_eq!(m.step(600, true, false), (true, true, true));
        assert_eq!(m.step(700, false, false), (false, true, false));
    }
}
