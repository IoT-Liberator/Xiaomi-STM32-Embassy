//! Outputs and per-model policies used by the control task.
mod account;
mod filter;
mod lights;
mod particles;
mod supply;
pub(crate) use account::Account;
pub use account::Stats;
pub(crate) use filter::{Filter, Lifetime};
pub(crate) use lights::{LAMPS, lights};
pub(crate) use particles::SensorPower;
use purifier_profiles::tone::Tone;
pub use supply::Motor;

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
    /// The Elite's motor may turn. Low from an open contact on.
    pub release: bool,
    /// UV lamp of the Elite.
    pub uv: bool,
    /// A tone that starts now.
    pub tone: Option<Tone>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use product_inputs::Model;

    #[test]
    fn the_sensor_follows_the_unit_and_wakes_now_and_then() {
        let mut s = SensorPower::new(Model::Vb4, 500);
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
        let mut s = SensorPower::new(Model::Vb4, 0);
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
    fn the_filter_wears_by_time_and_air_and_the_tag_wins() {
        let mut f = Filter::new(crate::model::outputs(Model::Vb4).filter);
        assert_eq!(f.life(), None);
        assert!(!f.read([1; 7], 3600));
        for s in 0..=300 {
            f.step(s * 1000, true, 0);
        }
        assert_eq!(f.use_s(), 3900);
        assert!(f.write_due());
        assert!(f.read([1; 7], 3600), "the tag is behind");
        f.written();
        assert!(!f.write_due());
        // 1.5 and 2 in worse air, nothing while off.
        for s in 301..=310 {
            f.step(s * 1000, true, if s <= 305 { 3 } else { 5 });
        }
        assert_eq!(f.use_s(), 3900 + 17);
        f.step(400_000, false, 5);
        f.step(400_500, true, 5);
        assert_eq!(f.use_s(), 3917);
        // A page gone wrong is not taken over.
        assert!(!f.read([1; 7], u32::MAX));
        assert_eq!(f.use_s(), 3917);
        // After a door what the tag says counts, for any tag.
        f.forget();
        assert_eq!(f.life(), None);
        assert!(!f.read([1; 7], 10));
        assert_eq!(f.use_s(), 10);
        assert!(!f.read([2; 7], 7));
        assert_eq!(f.use_s(), 7);
    }

    #[test]
    fn life_is_a_share_of_7000_hours() {
        for (hours, pct, days) in [
            (0, 100, 291),
            (69, 100, 288),
            (70, 99, 288),
            (3500, 50, 145),
            (6999, 1, 0),
            (7000, 0, 0),
            (9000, 0, 0),
        ] {
            let mut f = Filter::new(crate::model::outputs(Model::Vb4).filter);
            f.read([1; 7], hours * 3600);
            let life = f.life().unwrap();
            assert_eq!(
                (life.life_pct, u32::from(life.used_hours), f.days_left()),
                (pct, hours, Some(days))
            );
        }
    }

    #[test]
    fn the_lights_need_power_brightness_and_a_reading() {
        use Model::{Mb5, Meb1, Vb4, Za1};
        for (model, band, bright, dim) in [
            (Mb5, 1, [6, 9, 0, 0, 0], [2, 3, 0, 0, 0]),
            (Vb4, 5, [0, 7, 0, 0, 0], [0, 3, 0, 0, 0]),
            (Meb1, 0, [0, 0, 70, 100, 100], [0, 0, 14, 10, 10]),
            (Meb1, 1, [100, 50, 40, 100, 100], [20, 10, 8, 10, 10]),
            (Meb1, 2, [100, 15, 5, 100, 100], [20, 3, 1, 10, 10]),
            (Meb1, 4, [0, 100, 0, 100, 100], [0, 20, 0, 10, 10]),
            (Za1, 1, [30, 0, 0, 70, 0], [15, 0, 0, 50, 0]),
            (Za1, 2, [0, 30, 0, 70, 0], [0, 15, 0, 50, 0]),
            (Za1, 5, [0, 0, 30, 70, 0], [0, 0, 15, 50, 0]),
        ] {
            assert_eq!(lights(model, true, 2, Some(band)), bright, "{model:?}");
            assert_eq!(lights(model, true, 1, Some(band)), dim, "{model:?}");
        }
        // Display dark, no reading, off: at most the keys glow.
        for (model, dark, none, off) in [
            (Vb4, [0; 5], [0; 5], [0; 5]),
            (
                Meb1,
                [0, 0, 0, 10, 10],
                [0, 0, 0, 100, 100],
                [0, 0, 0, 0, 10],
            ),
            (Za1, [0, 0, 0, 10, 0], [0, 0, 0, 70, 0], [0, 0, 0, 10, 0]),
        ] {
            assert_eq!(lights(model, true, 0, Some(1)), dark);
            assert_eq!(lights(model, true, 2, None), none);
            assert_eq!(lights(model, false, 2, Some(1)), off);
        }
    }

    #[test]
    fn each_model_rounds_the_rest_of_its_filter_as_its_original() {
        for (model, used, percent) in [
            (Model::Meb1, 1000, 88),
            (Model::Meb1, 8000, 3),
            (Model::Vb4, 1000, 86),
            (Model::Mb5, 10, 100),
            (Model::Za1, 10, 99),
            (Model::Za1, 4000, 0),
        ] {
            assert_eq!(
                crate::model::outputs(model).filter.percent(used),
                percent,
                "{model:?}"
            );
        }
    }

    #[test]
    fn the_host_sets_the_hours_of_a_known_tag() {
        let mut f = Filter::new(crate::model::outputs(Model::Vb4).filter);
        f.set_hours(5);
        assert!(!f.write_due());
        f.read([1; 7], 3600);
        f.set_hours(5);
        assert!(f.write_due() && f.read([1; 7], 3600));
        assert_eq!(f.use_s(), 18_000);
    }

    #[test]
    fn elite_and_smartmi_run_their_sensor_with_the_unit() {
        let mut elite = SensorPower::new(Model::Meb1, 0);
        assert!(!elite.step(0, false, true));
        assert!(elite.step(10, true, false));
        assert!(!elite.awaited(14_009) && elite.awaited(14_010));
        assert!(!elite.step(20_000, false, true) && !elite.awaited(60_000));
        let mut smartmi = SensorPower::new(Model::Za1, 0);
        assert!(smartmi.step(1990, false, true) && !smartmi.step(2000, false, true));
        assert!(smartmi.step(5000, true, true) && smartmi.step(6000, false, true));
        assert!(smartmi.step(7990, false, true) && !smartmi.step(8000, false, true));
        assert!(!smartmi.step(2_000_000, false, true));
    }

    #[test]
    fn the_elites_motor_has_its_supply_before_the_clock() {
        let mut m = Motor::default();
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
