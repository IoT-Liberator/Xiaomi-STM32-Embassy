//! Extend the UART trace after all factory readbacks. Both images
//! receive the same writes, load and key presses. Compare the timer signal
//! separately from feedback. The inertia in the model is not a bench fit.
use super::{write_property, Experiment, Machine};
use crate::profiles::MotorSweep;
use cortexsim_purifier::product::ProductBoard;

impl Experiment<'_, ProductBoard> {
    fn set(&mut self, s: u32, p: u32, value: &str) -> Result<(), &'static str> {
        let (_, reply) = self.request(write_property(s, p, value))?;
        if reply != format!("result {s} {p} 0") {
            return Err("motor command rejected");
        }
        Ok(())
    }

    fn rpm(&mut self) -> Result<u32, &'static str> {
        self.read((9, 1))?
            .parse()
            .map_err(|_| "invalid tachometer value")
    }

    pub(crate) fn check_motor_sweep(&mut self, expected: &MotorSweep) -> Result<(), &'static str> {
        let id = self.profile.selector;
        let side = if self.original { "OEM" } else { "CANDIDATE" };
        let property = expected.favorite_property;
        self.set(2, 1, "true")?;
        let cloud = self.profile.network == "cloud";
        if cloud {
            // Let the startup report burst complete. On the 0058 reference
            // the next-poll command can lack a reply during that burst.
            self.run_for(1000)?;
        }
        self.set(2, 4, "1")?;
        self.run_for(3000)?;
        if self.board.clock() != expected.sleep_hz || self.read((2, 4))? != "1" {
            return Err("Sleep clock or mode");
        }
        if cloud {
            eprintln!(
                "{id} {side} Sleep PASS network=cloud hz={}",
                expected.sleep_hz
            );
            return Ok(());
        }
        // Keep the entire speed and stall sweep on one repeatable timeline.
        self.set(2, 4, "2")?;
        self.run_for(3000)?;
        let default_hz = expected
            .levels
            .iter()
            .find(|(level, _)| *level == expected.favorite_default)
            .ok_or("missing default Favorite expectation")?
            .1;
        if self.board.clock() != default_hz
            || self.read((2, 4))? != "2"
            || self.read((9, property))? != expected.favorite_default.to_string()
        {
            return Err("default Favorite speed or mode");
        }

        let mut previous_hz = default_hz;
        for (index, &(level, hz)) in expected.levels.iter().enumerate() {
            self.set(9, property, &level.to_string())?;
            self.run_for(2000)?;
            let fg = self.board.fan.borrow().fg_pulses;
            self.run_for(1000)?;
            let pulses = self.board.fan.borrow().fg_pulses - fg;
            let running = self.board.clock();
            let rpm = self.rpm()?;
            let stored = self.read((9, property))?;
            eprintln!("{id} {side} Favorite level={level} hz={running} pulses={pulses} rpm={rpm}");
            if running != hz || stored != level.to_string() {
                return Err("Favorite command or readback");
            }
            check_feedback(previous_hz, hz, pulses, rpm)?;
            if index + 1 == expected.levels.len() {
                // Capture phases differ. The original reports a reproducible
                // final reading. Our one-second window lags the rising command.
                if self.original && rpm != expected.original_rpm {
                    return Err("changed OEM tachometer reading");
                }
                if !self.original && !(previous_hz * 4..=hz * 4).contains(&rpm) {
                    return Err("candidate tachometer outside final step");
                }
            }
            previous_hz = hz;
        }
        self.check_stall(expected, previous_hz)?;
        self.check_feedback_windows(expected)?;
        eprintln!(
            "{id} {side} Motor PASS network=offline levels={} sleep_hz={}",
            expected.levels.len(),
            expected.sleep_hz
        );
        Ok(())
    }

    /// Repeat Favorite after the stall sequence, preserving the original
    /// three-second sweep. The first step is still coasting at ten seconds.
    fn check_feedback_windows(&mut self, expected: &MotorSweep) -> Result<(), &'static str> {
        if expected.levels.len() != expected.original_rpm_at_10s.len() {
            return Err("missing ten-second feedback expectation");
        }
        if !self.power()? {
            self.set(2, 1, "true")?;
            self.run_for(2000)?;
        }
        self.set(2, 4, "2")?;
        self.run_for(3000)?;
        let id = self.profile.selector;
        let side = if self.original { "OEM" } else { "CANDIDATE" };
        let mut previous = self.board.clock();
        for (&(level, hz), &reference) in expected.levels.iter().zip(expected.original_rpm_at_10s) {
            self.set(9, expected.favorite_property, &level.to_string())?;
            self.run_for(3000)?;
            let early = self.rpm()?;
            self.run_for(6000)?;
            let fg = self.board.fan.borrow().fg_pulses;
            self.run_for(1000)?;
            let pulses = self.board.fan.borrow().fg_pulses - fg;
            let rpm = self.rpm()?;
            eprintln!(
                "{id} {side} Feedback level={level} hz={hz} pulses={pulses} at3={early} at10={rpm}"
            );
            if self.board.clock() != hz || early == 0 {
                return Err("lost Favorite clock or feedback after restart");
            }
            check_feedback(previous, hz, pulses, rpm)?;
            if self.original && rpm != reference {
                return Err("changed OEM ten-second tachometer reading");
            }
            if hz < previous {
                if rpm >= early {
                    return Err("rotor did not slow after restart");
                }
            } else {
                check_steady_feedback(hz, pulses, rpm, self.original)?;
            }
            previous = hz;
        }
        Ok(())
    }

    fn check_stall(&mut self, expected: &MotorSweep, running: u32) -> Result<(), &'static str> {
        let id = self.profile.selector;
        let side = if self.original { "OEM" } else { "CANDIDATE" };
        let before = self.board.fan.borrow().run_episodes;
        self.board
            .fan
            .borrow_mut()
            .set_stalled(self.board.now_ps(), true);
        let mut idle = 0;
        let mut stop = None;
        for elapsed in 1..=20000 {
            self.run_for(1)?;
            match self.board.clock() {
                0 => {
                    stop.get_or_insert(elapsed);
                }
                3 if stop.is_none() => idle += 1,
                hz if hz == running && idle == 0 && stop.is_none() => {}
                _ => return Err("unexpected clock during stall"),
            }
        }
        let stopped = stop.ok_or("no stall stop")?;
        let starts = self.board.fan.borrow().run_episodes;
        eprintln!("{id} {side} Stall stop_ms={stopped} idle_ms={idle}");
        if self.original {
            if stopped != expected.original_stall_stop_ms || idle != expected.original_three_hz_ms {
                return Err("changed OEM stall timing");
            }
        } else if !(5998..=6002).contains(&stopped) || idle != 0 || starts != before {
            // At 474–550 Hz the last edge can precede the jam by one
            // period. The polled six-second latch has 1 ms resolution.
            return Err("candidate stall timing or uncommanded restart");
        }
        if self.power()? || self.rpm()? != 0 {
            return Err("stall did not clear power and measured speed");
        }

        // The OEM accepts a remote restart. The candidate requires a new
        // physical press, even once the rotor has been released.
        self.board
            .fan
            .borrow_mut()
            .set_stalled(self.board.now_ps(), false);
        self.set(2, 1, "true")?;
        self.run_for(2000)?;
        if self.power()? != self.original
            || self.board.clock() != if self.original { running } else { 0 }
        {
            return Err("remote restart after stall");
        }
        if !self.original && self.board.fan.borrow().run_episodes != starts {
            return Err("candidate pulse before local acknowledgement");
        }
        self.board.set_key(0, true);
        self.run_for(200)?;
        self.board.set_key(0, false);
        self.run_for(3000)?;
        // From ON, the combined key selects Auto. A dedicated Power key
        // switches off. From a latched stop, both acknowledge the fault.
        let hz = if !self.original {
            running
        } else if expected.combined_key {
            self.profile.expectations.original_auto_hz
        } else {
            0
        };
        if self.power()? != (hz != 0) || self.board.clock() != hz {
            return Err("key after remote restart request");
        }
        if !self.original && self.board.fan.borrow().run_episodes != starts + 1 {
            return Err("expected one locally acknowledged start");
        }
        if self.original {
            eprintln!(
                "{id} INTENTIONAL_DIFFERENCE StallRestart OEM=remote candidate-required=local"
            );
        }
        Ok(())
    }
}

/// One simulated pulse per input period, fifteen pulses per revolution.
/// At the initial step from full speed down to minimum the model is still
/// coasting. Echoing the requested speed as measured RPM would conceal it.
fn check_feedback(previous_hz: u32, hz: u32, pulses: u64, rpm: u32) -> Result<(), &'static str> {
    if pulses == 0 || rpm == 0 {
        return Err("missing running feedback");
    }
    if hz < previous_hz && (pulses <= u64::from(hz) || rpm <= hz * 4) {
        return Err("missing rotor inertia on descending step");
    }
    Ok(())
}

// The two one-second windows have independent phase. Each can differ
// from the rounded command by one pulse (four RPM). The original has its
// own pinned readings because some counters run beyond one second.
fn check_steady_feedback(
    hz: u32,
    pulses: u64,
    rpm: u32,
    original: bool,
) -> Result<(), &'static str> {
    if pulses.abs_diff(u64::from(hz)) > 1 {
        return Err("feedback did not settle at Favorite speed");
    }
    if !original && rpm.abs_diff(hz * 4) > 4 {
        return Err("candidate did not normalize feedback by elapsed time");
    }
    Ok(())
}

#[test]
fn the_original_counter_window_is_not_a_candidate_speed_target() {
    assert!(check_steady_feedback(474, 474, 1996, true).is_ok());
    assert!(check_steady_feedback(474, 474, 1996, false).is_err());
    assert!(check_steady_feedback(474, 473, 1896, false).is_ok());
    assert!(check_steady_feedback(474, 476, 1896, false).is_err());
    assert!(check_steady_feedback(474, 474, 1900, false).is_ok());
    assert!(check_steady_feedback(474, 474, 1901, false).is_err());
}

#[test]
fn the_clock_cannot_substitute_for_coasting_feedback() {
    assert!(check_feedback(500, 75, 231, 1116).is_ok());
    assert!(check_feedback(500, 75, 231, 300).is_err());
    assert!(check_feedback(500, 75, 0, 1116).is_err());
    assert!(check_feedback(75, 97, 128, 0).is_err());
}
