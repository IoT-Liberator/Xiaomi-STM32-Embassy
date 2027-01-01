//! Compare the factory host's view without exporting frames or arbitrary values.
//! Command results are checked synchronously in scenario.rs. The independent
//! product expectations are in profiles.rs and their packet plans in uart/timing.rs.
use super::{
    harness::miio::{EVENT, REPORT},
    profiles::{Address, BleOrder, ClockRequest, ContactOrder, ExtraNotifications, Preamble},
    Profile,
};
use firmware_scenarios::miio::tokens;

pub(super) mod polls;
pub(super) mod reports;
pub(super) mod timing;

type Check = Result<(), &'static str>;

// All assemblies pump the simulated radio every 20 ms.
const RADIO_STEP_MS: u64 = 20;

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
    pub end_ms: u64,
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
        let (triples, remainder) = values.as_chunks::<3>();
        if triples.is_empty() || !remainder.is_empty() {
            return Err("invalid report length");
        }
        let mut keys = Vec::new();
        for triple in triples {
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
            if key == p.expectations.power {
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
                if key == p.expectations.pm {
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

fn check_factory_exchange<'a>(
    p: &Profile,
    original: bool,
    phases: &Phases,
    lines: impl Iterator<Item = (u64, &'a str)>,
) -> Result<Traffic, &'static str> {
    let expected = p.expectations;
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
                if *product == expected.ble_product
                    && digits.len() == 4
                    && digits.bytes().all(|b| b.is_ascii_digit()) =>
            {
                let needs_version = expected.ble_order == BleOrder::AfterVersion;
                if !announced || version.is_some() != needs_version {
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
            ["time", "posix"] if expected.clock_request == ClockRequest::PosixWhenCloud => {
                time = true
            }
            ["time"] if expected.clock_request == ClockRequest::Bare => time = true,
            ["get_down"]
                if (ble && version.is_some())
                    || (expected.preamble == Preamble::EarlyPoll && !announced) =>
            {
                polls.push((n, ms));
            }
            ["set_mcu_auto_ota", "on"] if original => ota += 1,
            ["set_mcu_auto_ota", ..] => return Err("unexpected automatic update configuration"),
            [REPORT, fields @ ..] => reports.record(p, fields, n, ms, phases)?,
            [EVENT, "9", event] if *event == expected.notifications.door_event => {
                if !(phases.open.line..phases.close.line).contains(&n)
                    || reports.door.replace(n).is_some()
                {
                    return Err("duplicate or misplaced door event");
                }
            }
            ["model", name] if *name == p.model_line => {
                if (expected.preamble == Preamble::EchoOff && !echo)
                    || (expected.preamble == Preamble::EarlyPoll && polls.is_empty())
                {
                    return Err("missing startup preamble");
                }
                announced = true;
            }
            ["echo", "off"] if expected.preamble == Preamble::EchoOff && !announced => echo = true,
            ["result", ..] => replies += 1,
            _ => return Err("unexpected UART message"),
        }
    }
    if replies != phases.replies {
        return Err("unmatched command result");
    }
    let cloud = p.network == "cloud";
    if !ble || version.is_none() || !net || polls.is_empty() {
        return Err("incomplete factory handshake");
    }
    if mac != expected.metadata.mac() {
        return Err("MAC query");
    }
    if country != expected.metadata.country() {
        return Err("country query");
    }
    if time != expected.clock_request.required(cloud) {
        return Err("clock query");
    }
    if ota != i32::from(original && expected.original_auto_ota) {
        return Err("automatic update policy");
    }
    if cloud || expected.notifications.offline {
        if reports.power != [true, false, true, false] {
            return Err("missing power transitions");
        }
        if !reports.pm {
            return Err("missing PM notification");
        }
        let door = reports.door.ok_or("missing door event")?;
        let off = reports.off.ok_or("missing contact OFF")?;
        if (off < door) != (expected.notifications.contact_order == ContactOrder::OffBeforeDoor) {
            return Err("door event order");
        }
        if expected.notifications.extra == ExtraNotifications::Climate
            && !(reports.temp && reports.humidity)
        {
            return Err("missing climate notification");
        }
        if expected.notifications.extra == ExtraNotifications::Favorite && !reports.favorite {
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
    let traffic = check_factory_exchange(p, original, phases, lines)?;
    let side = if original { "OEM" } else { "CANDIDATE" };
    let packets = reports::check(p, original, phases, &traffic.reports);
    let cadence = polls::check(p, side, phases, &traffic.polls);
    packets.and(cadence)?;
    polls::summarize(p, side, phases, &traffic.polls);
    eprintln!(
        "{} {side} UART PASS network={} polls={} reports={} queries={}",
        p.selector,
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
        check_factory_exchange(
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
    assert!(check_factory_exchange(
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
        end_ms: 0,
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
        check_factory_exchange(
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
