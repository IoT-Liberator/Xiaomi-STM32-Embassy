//! Compare the factory host's view without exporting frames or arbitrary values.
//! Command results are checked synchronously in scenario.rs. Register the
//! observed property defaults, BLE identity and metadata requests here.
//! uart/timing.rs owns both network report plans and both fan-state poll cadences.
use super::{
    harness::miio::{EVENT, REPORT},
    Profile,
};
use cortexsim_purifier::miio::tokens;

#[path = "uart/polls.rs"]
mod polls;
#[path = "uart/reports.rs"]
mod reports;
#[path = "uart/timing.rs"]
mod timing;

type Address = (u32, u32);
type Check = Result<(), &'static str>;

// Board and ProductBoard pump the simulated radio every 20 ms.
const RADIO_STEP_MS: u64 = 20;

impl Profile {
    // Measured after normal OFF. Keep independent of candidate wire bindings.
    pub fn queries(&self) -> &'static [(Address, i32)] {
        match self.id {
            "mb3" => &[
                ((4, 3), 100),
                ((4, 5), 0),
                ((9, 1), 3500),
                ((9, 2), 0),
                ((10, 1), 2150),
                ((10, 2), 1900),
                ((10, 3), 1600),
                ((10, 4), 1300),
                ((10, 5), 770),
                ((10, 6), 390),
                ((10, 7), 2150),
                ((10, 10), 14),
                ((15, 12), 0),
            ],
            "meb1" => &[((9, 10), 0), ((9, 11), 0), ((14, 1), 14)],
            "mb5" => &[((9, 2), -1), ((9, 5), 12), ((9, 11), 0), ((14, 1), -1)],
            "vb4" => &[((9, 2), -1), ((9, 5), 12), ((9, 11), -1), ((14, 1), -1)],
            "za1" => &[
                ((10, 10), 14),
                ((13, 5), 1),
                ((13, 7), 1),
                ((15, 8), 0),
                ((15, 9), 0),
            ],
            "mb4" | "mb4a" => &[((4, 1), 100), ((4, 3), 0), ((9, 4), 0)],
            "rmb1" => &[
                ((4, 1), 0),
                ((4, 3), 1000),
                ((4, 4), 0),
                ((9, 10), 2),
                ((11, 4), 0),
            ],
            _ => unreachable!(),
        }
    }

    fn ble(&self) -> &str {
        match self.id {
            "mb3" => "1182",
            "meb1" => "7979",
            "mb5" => "5318",
            "vb4" => "4589",
            "za1" => "1167",
            "mb4" => "2819",
            "mb4a" => "4692",
            "rmb1" => "5251",
            _ => unreachable!(),
        }
    }

    fn door_event(&self) -> &str {
        match self.id {
            "mb3" | "za1" => "2",
            "meb1" => "4",
            _ => "3",
        }
    }
}

/// Serial line offset and virtual clock at each stimulus.
#[derive(Clone, Copy, Default)]
pub struct Stimulus {
    pub line: usize,
    pub ms: u64,
}

#[derive(Default)]
pub struct Phases {
    pub start: Stimulus,
    pub open: Stimulus,
    pub close: Stimulus,
    pub replies: usize,
    pub restart: Stimulus,
    pub stop: Stimulus,
}

#[derive(Default)]
struct Reports {
    power: Vec<bool>,
    off: Option<usize>,
    door: Option<usize>,
    pm: bool,
    temp: bool,
    humidity: bool,
    favorite: bool,
    packets: Vec<reports::Packet>,
}

impl Reports {
    fn record(
        &mut self,
        p: &Profile,
        fields: &[&str],
        n: usize,
        ms: u64,
        phases: &Phases,
    ) -> Check {
        let values = tokens(fields);
        if values.is_empty() || values.len() % 3 != 0 {
            return Err("invalid report length");
        }
        let mut keys = Vec::new();
        for triple in values.chunks_exact(3) {
            let key: Address = (
                triple[0].parse().map_err(|_| "invalid service")?,
                triple[1].parse().map_err(|_| "invalid property")?,
            );
            if keys.contains(&key) {
                return Err("duplicate property in report");
            }
            keys.push(key);
            let v = triple[2].as_str();
            if key.0 == 91 {
                return Err("unnegotiated service 91");
            }
            if key == p.power {
                let on = v
                    .parse::<bool>()
                    .map_err(|_| "invalid power notification")?;
                if on
                    != ((phases.start.line..phases.open.line).contains(&n)
                        || (phases.restart.line..phases.stop.line).contains(&n))
                {
                    return Err("power report out of phase");
                }
                if !on && (phases.open.line..phases.close.line).contains(&n) {
                    self.off.get_or_insert(n);
                }
                if self.power.last().copied().unwrap_or(false) != on {
                    self.power.push(on);
                }
            }
            if n < phases.open.line {
                if key == p.pm {
                    self.pm = matches!(v, "74" | "74.000000");
                }
                match key {
                    (3, 7) => self.temp = v == "22",
                    (3, 1) => self.humidity = v == "47",
                    (10, 10) => self.favorite = v == "14",
                    _ => {}
                }
            }
        }
        self.packets.push(reports::Packet { n, ms, keys });
        Ok(())
    }
}

struct Traffic {
    reports: Vec<reports::Packet>,
    polls: Vec<(usize, u64)>,
}

fn protocol<'a>(
    p: &Profile,
    original: bool,
    phases: &Phases,
    lines: impl Iterator<Item = (u64, &'a str)>,
) -> Result<Traffic, &'static str> {
    let (mut ble, mut mac, mut country, mut net, mut time, mut ota) =
        (false, false, false, false, false, 0);
    let mut reports = Reports::default();
    let mut polls = Vec::new();
    let mut replies = 0;
    let mut announced = false;
    let mut echo = false;
    let mut version: Option<&str> = None;
    for (n, (ms, line)) in lines.enumerate() {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        match words.as_slice() {
            ["ble_config", "set", product, digits]
                if *product == p.ble()
                    && digits.len() == 4
                    && digits.bytes().all(|b| b.is_ascii_digit()) =>
            {
                if !announced || version.is_some() == (p.id == "mb3") {
                    return Err("BLE announcement order");
                }
                ble = true;
            }
            ["mcu_version", digits] => {
                if !announced || version.is_some_and(|seen| seen != *digits) {
                    return Err("inconsistent version announcement");
                }
                version = Some(digits);
            }
            ["net"] => net = true,
            ["mac"] => mac = true,
            ["country_code"] => country = true,
            ["time", "posix"] if p.id == "mb3" => time = true,
            ["time"] if matches!(p.id, "mb4" | "mb4a") => time = true,
            ["get_down"] if (ble && version.is_some()) || (p.id == "rmb1" && !announced) => {
                polls.push((n, ms));
            }
            ["set_mcu_auto_ota", "on"] if original => ota += 1,
            ["set_mcu_auto_ota", ..] => return Err("unexpected automatic update configuration"),
            [REPORT, fields @ ..] => reports.record(p, fields, n, ms, phases)?,
            [EVENT, "9", event] if *event == p.door_event() => {
                if !(phases.open.line..phases.close.line).contains(&n)
                    || reports.door.replace(n).is_some()
                {
                    return Err("duplicate or misplaced door event");
                }
            }
            ["model", name] if *name == p.model => {
                if (p.id == "meb1" && !echo) || (p.id == "rmb1" && polls.is_empty()) {
                    return Err("missing startup preamble");
                }
                announced = true;
            }
            ["echo", "off"] if p.id == "meb1" && !announced => echo = true,
            ["result", ..] => replies += 1,
            _ => return Err("unexpected UART message"),
        }
    }
    if replies != phases.replies {
        return Err("unmatched command result");
    }
    let id = p.id;
    let cloud = p.network == "cloud";
    if !ble || version.is_none() || !net || polls.is_empty() {
        return Err("incomplete factory handshake");
    }
    if mac != matches!(id, "meb1" | "mb5" | "vb4" | "mb4" | "mb4a") {
        return Err("MAC query");
    }
    if country != matches!(id, "meb1" | "za1" | "mb4a" | "rmb1") {
        return Err("country query");
    }
    if time != ((cloud && id == "mb3") || matches!(id, "mb4" | "mb4a")) {
        return Err("clock query");
    }
    if ota != i32::from(original && matches!(id, "mb5" | "vb4" | "rmb1")) {
        return Err("automatic update policy");
    }
    if cloud || !matches!(id, "meb1" | "za1" | "rmb1") {
        if reports.power != [true, false, true, false] {
            return Err("missing power transitions");
        }
        if !reports.pm {
            return Err("missing PM notification");
        }
        let door = reports.door.ok_or("missing door event")?;
        let off = reports.off.ok_or("missing contact OFF")?;
        if (off < door) != matches!(id, "meb1" | "mb4" | "mb4a") {
            return Err("door event order");
        }
        if id == "rmb1" && !(reports.temp && reports.humidity) {
            return Err("missing climate notification");
        }
        if id == "za1" && !reports.favorite {
            return Err("missing Favorite notification");
        }
    } else if !reports.packets.is_empty() || reports.door.is_some() {
        return Err("unsolicited traffic offline");
    }
    Ok(Traffic {
        reports: reports.packets,
        polls,
    })
}

pub fn check<'a>(
    p: &Profile,
    original: bool,
    phases: &Phases,
    lines: impl Iterator<Item = (u64, &'a str)>,
) -> Check {
    let traffic = protocol(p, original, phases, lines)?;
    let side = if original { "OEM" } else { "CANDIDATE" };
    let packets = reports::check(p, original, phases, &traffic.reports);
    let cadence = polls::check(p, side, phases, &traffic.polls);
    packets.and(cadence)?;
    eprintln!(
        "{} {side} UART PASS network={} polls={} reports={} queries={}",
        p.id,
        p.network,
        traffic.polls.len(),
        traffic.reports.len(),
        p.queries().len()
    );
    Ok(())
}

#[cfg(test)]
use super::harness::miio::BLE_SET;

#[test]
fn an_offline_elite_must_accept_commands_without_leaking_telemetry() {
    let profile = Profile::new("meb1");
    let phases = Phases::default();
    let lines = [
        "echo off",
        "model zhimi.airp.meb1",
        "mcu_version 0001",
        &format!("{BLE_SET} 7979 0001"),
        "mac",
        "country_code",
        "net",
        "get_down",
    ];
    let run = |extra: &str| {
        protocol(
            &profile,
            false,
            &phases,
            lines.iter().copied().chain([extra]).map(|line| (0, line)),
        )
    };
    assert!(run("get_down").is_ok());
    assert!(run("result 2 1 0 false").is_err());
    for line in [
        &format!("{REPORT} 2 1 false"),
        &format!("{REPORT} 91 3 0"),
        &format!("{EVENT} 9 4"),
        "set_mcu_auto_ota on",
        "time posix",
        &format!("{BLE_SET} 1167 0001"),
    ] {
        assert!(run(line).is_err());
    }
    assert!(protocol(
        &profile,
        false,
        &phases,
        lines[..5].iter().map(|line| (0, *line))
    )
    .is_err());
}

#[test]
fn an_oem_update_request_cannot_become_a_candidate_requirement() {
    let profile = Profile::new("mb5");
    let at = |line| Stimulus { line, ms: 0 };
    let phases = Phases {
        start: at(6),
        open: at(7),
        close: at(9),
        replies: 0,
        restart: at(9),
        stop: at(10),
    };
    let lines = [
        "model zhimi.airp.mb5",
        "mcu_version 0023",
        &format!("{BLE_SET} 5318 0023"),
        "mac",
        "net",
        "get_down",
        &format!("{REPORT} 2 1 true 3 4 74"),
        &format!("{EVENT} 9 3 "),
        &format!("{REPORT} 2 1 false"),
        &format!("{REPORT} 2 1 true"),
        &format!("{REPORT} 2 1 false"),
    ];
    let run = |original, lines: &[&str]| {
        protocol(
            &profile,
            original,
            &phases,
            lines.iter().map(|line| (0, *line)),
        )
    };
    assert!(run(false, &lines).is_ok());
    assert!(run(true, &lines).is_err());
    let mut stock = lines.to_vec();
    stock.push("set_mcu_auto_ota on");
    assert!(run(true, &stock).is_ok());
    assert!(run(false, &stock).is_err());
    let mutations: &[(usize, &str)] = &[
        (4, &format!("{REPORT} 2 1 true")),
        (6, &format!("{REPORT} 2 1 true")),
        (6, &format!("{REPORT} 2 1 true 3 4 74 91 3 0")),
        (6, &format!("{REPORT} 2 1 true 3 4 74 3 4 999")),
        (7, &format!("{EVENT} 9 4")),
        (8, &format!("{EVENT} 9 3")),
        (10, "get_down"),
    ];
    for &(i, s) in mutations {
        let mut bad = lines;
        bad[i] = s;
        assert!(run(false, &bad).is_err());
    }
}
