//! Compare the factory host's view without exporting frames or arbitrary values.
//! Command results are checked synchronously in scenario.rs.
use super::Profile;
use cortexsim_purifier::miio::tokens;

type Address = (u32, u32);
type Check = Result<(), &'static str>;

impl Profile {
    // Measured after normal OFF. Keep independent of candidate wire bindings.
    pub fn queries(&self) -> &'static [(Address, i32)] {
        match self.id {
            "mb3" => &[((4, 3), 100), ((4, 5), 0)],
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

/// Line offsets at the instant of each stimulus. Wall-clock delays and the
/// number of properties per packet vary across the pinned images.
#[derive(Default)]
pub struct Phases {
    pub start: usize,
    pub open: usize,
    pub restart: usize,
    pub stop: usize,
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
    count: usize,
}

impl Reports {
    fn record(&mut self, p: &Profile, fields: &[&str], n: usize, phases: &Phases) -> Check {
        let values = tokens(fields);
        if values.is_empty() || values.len() % 3 != 0 {
            return Err("invalid report length");
        }
        self.count += 1;
        for triple in values.chunks_exact(3) {
            let key: Address = (
                triple[0].parse().map_err(|_| "invalid service")?,
                triple[1].parse().map_err(|_| "invalid property")?,
            );
            let v = triple[2].as_str();
            if key.0 == 91 {
                return Err("unnegotiated service 91");
            }
            if key == p.power {
                let on = v
                    .parse::<bool>()
                    .map_err(|_| "invalid power notification")?;
                if on
                    != ((phases.start..phases.open).contains(&n)
                        || (phases.restart..phases.stop).contains(&n))
                {
                    return Err("power report out of phase");
                }
                if !on && (phases.open..phases.restart).contains(&n) {
                    self.off.get_or_insert(n);
                }
                if self.power.last().copied().unwrap_or(false) != on {
                    self.power.push(on);
                }
            }
            if key == p.pm && n < phases.open && matches!(v, "74" | "74.000000") {
                self.pm = true;
            }
            self.temp |= key == (3, 7) && v == "22";
            self.humidity |= key == (3, 1) && v == "47";
            self.favorite |= key == (10, 10) && v == "14";
        }
        Ok(())
    }
}

pub fn check<'a>(
    p: &Profile,
    original: bool,
    phases: &Phases,
    lines: impl Iterator<Item = &'a str>,
) -> Check {
    let (mut ble, mut version, mut mac, mut country, mut net, mut time, mut ota) =
        (false, false, false, false, false, false, 0);
    let mut reports = Reports::default();
    let mut polls = 0;
    for (n, line) in lines.enumerate() {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        match words.as_slice() {
            ["ble_config", "set", product, digits]
                if *product == p.ble()
                    && digits.len() == 4
                    && digits.bytes().all(|b| b.is_ascii_digit()) =>
            {
                if version == (p.id == "mb3") {
                    return Err("BLE announcement order");
                }
                ble = true;
            }
            ["mcu_version", _] => version = true,
            ["net"] => net = true,
            ["mac"] => mac = true,
            ["country_code"] => country = true,
            ["time", "posix"] if p.id == "mb3" => time = true,
            ["time"] if matches!(p.id, "mb4" | "mb4a") => time = true,
            ["get_down"] => polls += 1,
            ["set_mcu_auto_ota", "on"] if original => ota += 1,
            ["set_mcu_auto_ota", ..] => return Err("unexpected automatic update configuration"),
            ["properties_changed", fields @ ..] => reports.record(p, fields, n, phases)?,
            ["event_occured", "9", event] if *event == p.door_event() => {
                if !(phases.open..phases.restart).contains(&n) || reports.door.replace(n).is_some()
                {
                    return Err("duplicate or misplaced door event");
                }
            }
            ["model", name] if *name == p.model => {}
            ["echo", "off"] if p.id == "meb1" => {}
            ["result", ..] => {}
            _ => return Err("unexpected UART message"),
        }
    }
    let id = p.id;
    let cloud = p.network == "cloud";
    if !ble || !version || !net || polls == 0 {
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
    } else if reports.count != 0 || reports.door.is_some() {
        return Err("unsolicited traffic offline");
    }
    let side = if original { "OEM" } else { "CANDIDATE" };
    eprintln!(
        "{id} {side} UART PASS network={} polls={polls} reports={} queries={}",
        p.network,
        reports.count,
        p.queries().len()
    );
    Ok(())
}

#[test]
fn an_offline_elite_must_accept_commands_without_leaking_telemetry() {
    let profile = Profile::new("meb1");
    let phases = Phases::default();
    let lines = [
        "mcu_version 0001",
        "ble_config set 7979 0001",
        "mac",
        "country_code",
        "net",
        "get_down",
    ];
    let run = |extra: &str| {
        check(
            &profile,
            false,
            &phases,
            lines.iter().copied().chain([extra]),
        )
    };
    assert!(run("result 2 1 0 false").is_ok());
    for line in [
        "properties_changed 2 1 false",
        "properties_changed 91 3 0",
        "event_occured 9 4",
        "set_mcu_auto_ota on",
        "time posix",
        "ble_config set 1167 0001",
    ] {
        assert!(run(line).is_err());
    }
    assert!(check(&profile, false, &phases, lines[..5].iter().copied()).is_err());
}

#[test]
fn an_oem_update_request_cannot_become_a_candidate_requirement() {
    let profile = Profile::new("mb5");
    let phases = Phases {
        start: 5,
        open: 6,
        restart: 8,
        stop: 9,
    };
    let lines = [
        "mcu_version 0023",
        "ble_config set 5318 0023",
        "mac",
        "net",
        "get_down",
        "properties_changed 2 1 true 3 4 74",
        "event_occured 9 3 ",
        "properties_changed 2 1 false",
        "properties_changed 2 1 true",
        "properties_changed 2 1 false",
    ];
    let run = |original, lines: &[&str]| check(&profile, original, &phases, lines.iter().copied());
    assert!(run(false, &lines).is_ok());
    assert!(run(true, &lines).is_err());
    let mut stock = lines.to_vec();
    stock.push("set_mcu_auto_ota on");
    assert!(run(true, &stock).is_ok());
    assert!(run(false, &stock).is_err());
    for (i, s) in [
        (3, "properties_changed 2 1 true"),
        (5, "properties_changed 2 1 true"),
        (5, "properties_changed 2 1 true 3 4 74 91 3 0"),
        (6, "event_occured 9 4"),
        (7, "event_occured 9 3"),
        (9, "get_down"),
    ] {
        let mut bad = lines;
        bad[i] = s;
        assert!(run(false, &bad).is_err());
    }
}
