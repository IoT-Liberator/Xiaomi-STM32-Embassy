//! One script for both images. Only normalized results may leave the harness.
mod motor;

use super::harness::miio::{read_property, write_property};
use super::{oracle::Observation, uart::Stimulus, ProductBoard, Profile};
use cortexsim_core::{board::Board, mcu::Stop};

pub struct Experiment<'a> {
    pub profile: &'a Profile,
    pub board: &'a mut ProductBoard,
    pub original: bool,
    pub replies: usize,
    pub first_drive: Option<(u64, u32)>,
}

impl Experiment<'_> {
    fn stimulus(&self, line: usize) -> Stimulus {
        Stimulus {
            line,
            ms: self.board.mcu.ns() / 1_000_000,
        }
    }

    fn run_for(&mut self, ms: u64) -> Result<(), &'static str> {
        let end = self.board.mcu.ns() + ms * 1_000_000;
        while self.board.mcu.ns() < end {
            // The original 4 Pro can exceed CortexSim's 4096-record limit in
            // one experiment. Inspect each slice before reusing the buffer.
            let next = (self.board.mcu.ns() + 1_000_000).min(end);
            let n = self.board.host.lines.len();
            let sent = self.board.host.sent.len();
            let stop = self.board.run_until_ns(next);
            if self.first_drive.is_none() && self.board.clock() > 0 {
                self.first_drive = Some((self.board.mcu.ns() / 1_000_000, self.board.clock()));
            }
            // Acknowledge the original's door event workaround on simulated USART1.
            if let Some(suffix) = self
                .profile
                .expectations
                .original_door_ack_suffix
                .filter(|_| self.original)
            {
                if self.board.host.lines[n..]
                    .iter()
                    .any(|(_, v)| v.strip_prefix(super::harness::miio::EVENT) == Some(suffix))
                    && self.board.host.sent.len() == sent
                {
                    let sys = &self.board.mcu.sys;
                    sys.uart_send(1, 0x4001_1000, b"ok\r")
                        .map_err(|_| "door acknowledgement requires USART1")?;
                }
            }
            let mut events = self.board.mcu.sys.strict.errors.borrow_mut();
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

    /// Return the line offset immediately after delivery, not enqueue time.
    /// The radio answers get_down in the same simulated millisecond.
    fn request(&mut self, command: String) -> Result<(usize, String), &'static str> {
        let host = &mut self.board.host;
        let n = host.lines.len();
        let sent = host.sent.len();
        host.queue.push_back(command.clone());
        for _ in 0..100 {
            self.run_for(20)?;
            let host = &mut self.board.host;
            if let Some((index, reply)) =
                delivered_reply(&host.lines[n..], &host.sent[sent..], &command)?
            {
                self.replies += 1;
                return Ok((n + index, reply.trim_end_matches(' ').to_owned()));
            }
        }
        Err("no reply in two seconds")
    }

    fn read(&mut self, (s, p): (u32, u32)) -> Result<String, &'static str> {
        let (_, reply) = self.request(read_property(s, p))?;
        reply
            .strip_prefix(&format!("result {s} {p} 0 "))
            .map(str::to_string)
            .ok_or("invalid property reply")
    }

    fn power(&mut self) -> Result<bool, &'static str> {
        match self.read(self.profile.expectations.power)?.as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err("invalid power reading"),
        }
    }

    pub fn run(&mut self, compare: bool) -> Result<Observation, &'static str> {
        self.board.pms.borrow_mut().pm25 = 74;
        self.run_for(8000)?;
        let identity = format!("model {}", self.profile.model_line);
        let mut messages = self.board.host.lines.iter().map(|(_, text)| text.as_str());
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

        observation.startup_hz = self.board.clock();
        observation.startup_starts = self
            .board
            .fan
            .borrow()
            .run_episodes
            .try_into()
            .map_err(|_| "invalid startup count")?;
        let (s, p) = self.profile.expectations.power;
        let (start, reply) = self.request(write_property(s, p, "true"))?;
        let mut phases = super::uart::Phases {
            start: self.stimulus(start),
            ..Default::default()
        };
        if reply != format!("result {s} {p} 0") {
            return Err("power command rejected");
        }
        // Include the first complete automatic speed interval after sensor warm-up.
        self.run_for(18000)?;
        if let Some(sweep) = &self.profile.expectations.motor_sweep {
            let (at, hz) = self.first_drive.ok_or("no drive after ON")?;
            let delivered = self.board.host.lines[start - 1].0;
            let latency = at
                .checked_sub(delivered)
                .ok_or("drive preceded ON delivery")?;
            // The common Auto curve always starts at its lowest anchor.
            // One original starts directly at the selected Auto speed.
            let expected = if self.original {
                sweep.original_first_hz
            } else {
                sweep.sleep_hz
            };
            if hz != expected {
                return Err("first Auto clock after ON");
            }
            let side = if self.original { "OEM" } else { "CANDIDATE" };
            eprintln!(
                "{} {side} FirstDrive network={} latency_ms={latency} hz={hz}",
                self.profile.selector, self.profile.network
            );
        }
        observation.power = self.power()?;
        let value = self.read(self.profile.expectations.pm)?;
        // Elite encodes integers with six decimal places. Preserve exact values.
        observation.pm = value
            .strip_suffix(".000000")
            .unwrap_or(&value)
            .parse()
            .map_err(|_| "invalid particle reading")?;
        observation.running = self.board.clock();
        let starts_before_opening = self.board.fan.borrow().run_episodes;
        let open = self.board.host.lines.len();
        phases.open = self.stimulus(open);
        self.board.set_guard(true);
        let idle =
            super::oracle::idle_hz(self.profile.selector, &observation.version, self.original);
        // On 4 Lite cloud the first interval still runs at the previous
        // frequency. Count consecutive 3 Hz samples from the pinned phase.
        let delay = if self.original {
            self.profile
                .expectations
                .original_previous_hz_ms(self.profile.network == "cloud")
        } else {
            0
        };
        // A stopped reference can enter its documented 2 Hz idle state.
        // Count every zero-to-nonzero edge, including sub-sample pulses
        // and any start during the power query. The candidate must have none.
        for elapsed in 1..=1500 {
            self.run_for(1)?;
            let hz = self.board.clock();
            if elapsed <= delay && hz != observation.running {
                return Err("unexpected 4 Lite clock before idle transition");
            }
            if hz == 3
                && elapsed == observation.initial_three_hz_ms + 1 + delay
                && self.board.fan.borrow().run_episodes == starts_before_opening + 1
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
        let starts = self.board.fan.borrow().run_episodes;
        observation.open_starts = starts
            .checked_sub(starts_before_opening)
            .and_then(|n| n.try_into().ok())
            .ok_or("invalid open-contact start count")?;
        observation.resumed_open |= self.board.clock() > idle;
        let close = self.board.host.lines.len();
        phases.close = self.stimulus(close);
        self.board.set_guard(false);
        self.run_for(2000)?;
        observation.closed = self.board.clock();
        observation.still_off = !self.power()?;
        observation.restarts = (self.board.fan.borrow().run_episodes - starts)
            .try_into()
            .map_err(|_| "invalid start count")?;
        // Confirm that a new request works and measure normal OFF independently
        // of the contact. The 4 Pro and Smartmi originals keep a slow idle clock.
        {
            for on in [true, false] {
                let (delivered, reply) =
                    self.request(write_property(s, p, if on { "true" } else { "false" }))?;
                if on {
                    phases.restart = self.stimulus(delivered);
                } else {
                    phases.stop = self.stimulus(delivered);
                }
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
        // The STM32F0 motor is still coasting. Test feedback, not an exact RPM
        // sampled at a different point in each host's polling cycle.
        if firmware_scenarios::segmented_model(self.profile.selector).is_some()
            && !matches!(self.read((9, 1))?.parse::<u32>(), Ok(1..))
        {
            return Err("missing coasting feedback");
        }
        phases.replies = self.replies;
        phases.end_ms = self.board.mcu.ns() / 1_000_000;
        super::uart::check(
            self.profile,
            self.original,
            &phases,
            self.board
                .host
                .lines
                .iter()
                .map(|(ms, text)| (*ms, text.as_str())),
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

type Line = (u64, String);

fn delivered_reply<'a>(
    lines: &'a [Line],
    sent: &[Line],
    command: &str,
) -> Result<Option<(usize, &'a str)>, &'static str> {
    let Some((at, _)) = sent.iter().find(|(_, s)| s == command) else {
        return if firmware_scenarios::command_reply(lines).is_some() {
            Err("reply before delivery")
        } else {
            Ok(None)
        };
    };
    let poll = lines
        .iter()
        .position(|(t, line)| t == at && line == "get_down")
        .ok_or("command delivered without poll")?;
    let delivered = poll + 1;
    if firmware_scenarios::command_reply(&lines[..delivered]).is_some() {
        return Err("reply before poll");
    }
    Ok(firmware_scenarios::command_reply(&lines[delivered..]).map(|text| (delivered, text)))
}

#[test]
fn the_queue_is_not_proof_of_command_delivery() {
    let command = &read_property(2, 1);
    let sent = [(12, command.to_owned())];
    let poll = (12, "get_down".to_owned());
    let result = (13, "result 2 1 0 false".to_owned());
    assert!(delivered_reply(std::slice::from_ref(&result), &[], command).is_err());
    assert!(delivered_reply(&[result.clone(), poll.clone()], &sent, command).is_err());
    assert!(delivered_reply(std::slice::from_ref(&poll), &sent, command)
        .unwrap()
        .is_none());
    assert_eq!(
        delivered_reply(&[poll, result], &sent, command).unwrap(),
        Some((1, "result 2 1 0 false"))
    );
}
