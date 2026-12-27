//! One script for both images. Only normalized results may leave the harness.
use super::harness::miio::{read_property, write_property};
use super::{oracle::Observation, Machine, Profile};
use cortexsim_core::mcu::Stop;

pub struct Experiment<'a, B> {
    pub profile: &'a Profile,
    pub board: &'a mut B,
    pub original: bool,
}

impl<B: Machine> Experiment<'_, B> {
    fn run_for(&mut self, ms: u64) -> Result<(), &'static str> {
        let end = self.board.mcu().ns() + ms * 1_000_000;
        while self.board.mcu().ns() < end {
            // The original 4 Pro can exceed CortexSim's 4096-record limit in
            // one experiment. Inspect each slice before reusing the buffer.
            let next = (self.board.mcu().ns() + 1_000_000).min(end);
            let n = self.board.host().lines.len();
            let sent = self.board.host().sent.len();
            let stop = self.board.advance(next);
            // The simulator peer misses the final space on Elite's door event.
            // Acknowledge it exactly once on the same simulated USART1.
            if self.original
                && self.profile.id == "meb1"
                && self.board.host().lines[n..]
                    .iter()
                    .any(|(_, v)| v == "event_occured 9 4 ")
                && self.board.host().sent.len() == sent
            {
                let sys = &self.board.mcu().sys;
                sys.p.f4.uart_rx.borrow_mut()[1].extend(b"ok\r");
                sys.p.rx_byte(sys, 0x4001_1000, 0);
            }
            let mut events = self.board.mcu().sys.strict.errors.borrow_mut();
            if events.len() >= 4096 {
                return Err("CortexSim access log saturated");
            }
            if events
                .iter()
                .any(|e| !self.original || !self.profile.known_access(e.addr, e.write))
            {
                return Err("unexpected peripheral or memory access");
            }
            events.clear();
            if stop != Stop::Reached {
                return Err("simulation stopped early");
            }
        }
        Ok(())
    }

    /// Wait for one complete reply before sending another command.
    fn request(&mut self, command: String) -> Result<String, &'static str> {
        let n = self.board.host().lines.len();
        self.board.host().queue.push_back(command);
        for _ in 0..100 {
            self.run_for(20)?;
            if let Some(reply) = firmware_scenarios::command_reply(&self.board.host().lines[n..]) {
                // Elite pads even a successful reply with a trailing space.
                return Ok(reply.trim_end_matches(' ').to_owned());
            }
        }
        Err("no reply in two seconds")
    }

    fn read(&mut self, (s, p): (u32, u32)) -> Result<String, &'static str> {
        let reply = self.request(read_property(s, p))?;
        reply
            .strip_prefix(&format!("result {s} {p} 0 "))
            .map(str::to_string)
            .ok_or("invalid property reply")
    }

    fn power(&mut self) -> Result<bool, &'static str> {
        match self.read(self.profile.power)?.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err("invalid power reading"),
        }
    }

    pub fn run(
        &mut self,
        door: fn(&mut B, bool),
        episodes: fn(&B) -> u64,
        compare: bool,
    ) -> Result<Observation, &'static str> {
        self.board.set_pm25(74);
        self.run_for(8000)?;
        let identity = format!("model {}", self.profile.model);
        let mut messages = self
            .board
            .host()
            .lines
            .iter()
            .map(|(_, text)| text.as_str());
        if messages.find(|line| line.starts_with("model ")) != Some(identity.as_str()) {
            return Err("wrong or missing model");
        }
        let version = messages
            .find_map(|line| line.strip_prefix("mcu_version "))
            .filter(|v| v.len() == 4 && v.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("missing four-digit version after model")?
            .to_owned();
        if !messages.any(|line| line == "get_down") {
            return Err("no poll after version");
        }
        let mut observation = Observation {
            version,
            ..Default::default()
        };
        if !compare {
            return Ok(observation);
        }

        let mut phases = super::uart::Phases {
            start: self.board.host().lines.len(),
            ..Default::default()
        };
        observation.startup_hz = self.board.clock();
        observation.startup_starts = episodes(self.board)
            .try_into()
            .map_err(|_| "invalid startup count")?;
        let (s, p) = self.profile.power;
        let reply = self.request(write_property(s, p, "true"))?;
        if reply != format!("result {s} {p} 0") {
            return Err("power command rejected");
        }
        // Include the first complete automatic speed interval after sensor warm-up.
        self.run_for(18000)?;
        observation.power = self.power()?;
        let value = self.read(self.profile.pm)?;
        // Elite encodes integers with six decimal places. Preserve exact values.
        observation.pm = value
            .strip_suffix(".000000")
            .unwrap_or(&value)
            .parse()
            .map_err(|_| "invalid particle reading")?;
        observation.running = self.board.clock();
        let starts_before_opening = episodes(self.board);
        phases.open = self.board.host().lines.len();
        door(self.board, true);
        let idle = super::oracle::idle_hz(self.profile.id, &observation.version, self.original);
        // A stopped reference can enter its documented 2 Hz idle state.
        // Count every zero-to-nonzero edge, including sub-sample pulses
        // and any start during the power query. The candidate must have none.
        for elapsed in 1..=1500 {
            self.run_for(1)?;
            let hz = self.board.clock();
            // On 4 Lite cloud the first interval still runs at the previous
            // frequency. Count consecutive 3 Hz samples from the pinned phase.
            let delay = u32::from(
                self.original && self.profile.id == "rmb1" && self.profile.network == "cloud",
            );
            if elapsed <= delay && hz != observation.running {
                return Err("unexpected 4 Lite clock before idle transition");
            }
            if hz == 3
                && elapsed == observation.initial_three_hz_ms + 1 + delay
                && episodes(self.board) == starts_before_opening + 1
            {
                observation.initial_three_hz_ms += 1;
            }
            if hz == 0 {
                observation.stop_ms.get_or_insert(elapsed);
            } else if observation.stop_ms.is_some() {
                if hz == idle {
                    observation.idle_transition_ms.get_or_insert(elapsed);
                } else {
                    observation.resumed_open = true;
                }
            }
        }
        observation.open = self.board.clock();
        observation.off = !self.power()?;
        let starts = episodes(self.board);
        observation.open_starts = starts
            .checked_sub(starts_before_opening)
            .and_then(|n| n.try_into().ok())
            .ok_or("invalid open-contact start count")?;
        observation.resumed_open |= self.board.clock() > idle;
        door(self.board, false);
        self.run_for(2000)?;
        observation.closed = self.board.clock();
        observation.still_off = !self.power()?;
        observation.restarts = (episodes(self.board) - starts)
            .try_into()
            .map_err(|_| "invalid start count")?;
        // Confirm that a new request works and measure normal OFF independently
        // of the contact. The 4 Pro and Smartmi originals keep a slow idle clock.
        {
            phases.restart = self.board.host().lines.len();
            for on in [true, false] {
                if !on {
                    phases.stop = self.board.host().lines.len();
                }
                let reply =
                    self.request(write_property(s, p, if on { "true" } else { "false" }))?;
                if reply != format!("result {s} {p} 0") {
                    return Err("normal ON or OFF rejected");
                }
                self.run_for(3000)?;
                if self.power()? != on {
                    return Err("normal power readback");
                }
                if on && self.board.clock() <= 2 {
                    return Err("drive did not restart on request");
                }
            }
            observation.normal_off = Some(self.board.clock());
        }
        for &(key, expected) in self.profile.queries() {
            if self.read(key)?.parse::<i32>() != Ok(expected) {
                return Err("unexpected factory property value");
            }
        }
        // The F0 motor is still coasting. Test feedback, not an exact RPM
        // sampled at a different point in each host's polling cycle.
        if firmware_scenarios::segmented_model(self.profile.id).is_some()
            && !matches!(self.read((9, 1))?.parse::<u32>(), Ok(1..))
        {
            return Err("missing coasting feedback");
        }
        super::uart::check(
            self.profile,
            self.original,
            &phases,
            self.board
                .host()
                .lines
                .iter()
                .map(|(_, text)| text.as_str()),
        )?;
        Ok(observation)
    }
}

#[test]
fn the_idle_clock_exception_never_applies_to_the_candidate() {
    use super::oracle::idle_hz;
    for (model, version) in [("vb4", "0027"), ("za1", "0021")] {
        assert_eq!(idle_hz(model, version, true), 2);
        assert_eq!(idle_hz(model, version, false), 0);
        assert_eq!(idle_hz(model, "9999", true), 0);
    }
    assert_eq!(idle_hz("mb3", "0017", true), 0);
}
