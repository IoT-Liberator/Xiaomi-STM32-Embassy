//! Rows of model_expectations.md: Auto as the original has it, and on a curve that the host
//! wrote (docs/AUTO_CURVE.md).

use crate::harness::unit::{MiioLink, Setup, Unit, both};

impl Unit {
    /// The speed that drives the motor, in that unit.
    fn demand(&mut self) -> i32 {
        let scale = self.expected().speed_per_hz;
        both!(self, b => {
            let hz = f64::from(b.fan.borrow().clock_hz());
            if scale == 1 { hz as i32 } else { (hz * f64::from(scale)).round() as i32 }
        })
    }
    /// Whether the motor gets this speed. The simulator tells whole Hz.
    fn runs_at(&mut self, speed: i32) -> bool {
        let unit = self.expected().speed_per_hz;
        self.demand().abs_diff(speed) <= unit
    }
    /// The fields of 91:30.
    fn curve(&mut self) -> Vec<Option<i32>> {
        self.get(91, 30).trim_matches('"').split(',').map(|v| v.parse().ok()).collect()
    }
}

/// `91:30` curve state.
pub fn curve_state() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    u.get(91, 30).split(',').count() == 16
}

/// Auto and Sleep as the original until a curve is written.
pub fn as_the_original_without_a_curve() -> bool {
    let mut u = Unit::new(Setup::default());
    u.quiet_coarse();
    u.on();
    u.run(35_000);
    let (_, y) = u.anchors();
    let field = u.curve();
    // The mean is there, the curve is not in use, and Auto keeps its step.
    assert_eq!((field[4], field[13]), (Some(0), Some(600)));
    let mut step = u.anchors().0.iter().rposition(|x| *x < 60).unwrap();
    if u.id == "mb5" {
        // So near to a limit it ends its way up one step early.
        step -= 1;
    }
    field[14] == Some(0) && u.runs_at(y[step]) && {
        let mode = u.ids().mode;
        u.set(mode.0, mode.1, "1");
        u.run(1000);
        u.runs_at(y[0])
    }
}

/// `91:31` curve with its gamma.
pub fn curve_with_its_gamma() -> bool {
    let mut u = Unit::new(Setup::default());
    u.quiet_coarse();
    u.on();
    if !u.accepts(91, 31, "\"0,1,150,0,5\"") || !u.accepts(91, 31, "\"1,2,100,0,1\"") {
        return false;
    }
    u.run(50_000);
    let (x, y) = u.anchors();
    let i = x.iter().rposition(|x| *x < 60).unwrap();
    let t = f64::from(60 - x[i]) / f64::from(x[i + 1] - x[i]);
    let want = f64::from(y[i]) + f64::from(y[i + 1] - y[i]) * t.powf(1.5);
    let field = u.curve();
    assert_eq!((field[4], field[5], field[6], field[9]), (Some(1), Some(1), Some(150), Some(2)));
    let near = |a: i32, b: f64| (f64::from(a) - b).abs() <= 4.0 + b / 100.0;
    let auto = near(field[14].unwrap(), want) && field[15] == field[14] && near(u.demand(), want);
    // Sleep is capped at the second anchor. The switch keeps the generation.
    let generation = field[2].unwrap();
    let switched = u.accepts(91, 32, &format!("\"1,{generation},1,2,0\""));
    u.run(50_000);
    auto && switched && u.curve()[2] == Some(generation) && near(u.demand(), f64::from(y[1]))
}

/// Coarse particles hold the curve up.
pub fn coarse_particles_hold_it_up() -> bool {
    // The simulated index of 100 is in the highest band, PM2.5 of 60 is not.
    let mut u = Unit::new(Setup::default());
    u.on();
    assert!(u.accepts(91, 31, "\"0,1,100,0,5\""));
    u.run(50_000);
    let (x, y) = u.anchors();
    if u.runs_at(y[5]) {
        return true;
    }
    // A profile without the coarse channel must still follow the fine
    // particle curve. A stopped motor or an arbitrary lower speed fails.
    let i = x.iter().rposition(|x| *x < 60).unwrap();
    let fine = y[i] + ((y[i + 1] - y[i]) * (60 - x[i]) + (x[i + 1] - x[i]) / 2)
        / (x[i + 1] - x[i]);
    assert!(u.runs_at(fine), "expected fine demand {fine}, got {}", u.demand());
    false
}
