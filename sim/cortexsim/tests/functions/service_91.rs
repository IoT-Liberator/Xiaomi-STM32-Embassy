//! Rows of model_expectations.md: the model line and what service 91 adds for our companion
//! (docs/protocols/service-91/README.md), but for its curves.

use crate::harness::is_version;
use crate::harness::unit::{both, MiioLink, Setup, Unit};

impl Unit {
    /// Whether the display ever shows something else than now within `ms`.
    fn picture_changes(&mut self, ms: u64) -> bool {
        let before = self.frame();
        (0..ms / 100).any(|_| {
            self.run(100);
            self.frame() != before
        })
    }
}

/// The startup announcement precedes the first get_down. Only a fresh
/// response, after the peer actually transmitted its request, counts.
fn answers(u: &mut Unit) -> bool {
    const REQUEST: &str = "down MIIO_model_req";
    let model =
        crate::harness::profile::product(crate::harness::image::selected_model()).model_line;
    let expected = format!("model {model}");
    let start = u.host().sent.len();
    let received = u.host().lines.len();
    u.host().queue.push_back(REQUEST.into());
    (0..100).any(|_| {
        u.run(20);
        let host = u.host();
        let Some((sent, _)) = host.sent[start..].iter().find(|(_, line)| line == REQUEST) else {
            return false;
        };
        host.lines[received..]
            .iter()
            .any(|(at, line)| at > sent && *line == expected)
    })
}

#[test]
fn the_first_model_request_needs_its_own_answer() {
    let mut u = Unit::silent(Setup::default());
    assert!(answers(&mut u));
    let host = u.host();
    let models: Vec<_> = host
        .lines
        .iter()
        .filter(|(_, l)| l.starts_with("model "))
        .collect();
    assert_eq!(models.len(), 2, "startup and the requested model");
    assert_eq!(models[0].1, models[1].1);
    let first_poll = host.first("get_down").unwrap().0;
    assert!(models[0].0 <= first_poll && models[1].0 > first_poll);
    assert!(answers(&mut u), "the previous reply was reused");
}

/// Model line on request, in every state.
pub fn model_line() -> bool {
    // At the first poll, running, off, after a fault.
    let mut u = Unit::silent(Setup::default());
    let mut all = answers(&mut u);
    u.run(3500);
    u.on();
    all &= answers(&mut u);
    let power = u.ids().power;
    u.set(power.0, power.1, "false");
    all &= answers(&mut u);
    u.on();
    both!(u, b => b.fan.borrow_mut().stalled = true);
    u.run(48_000);
    assert_ne!(
        u.get(91, 3).parse::<u32>().unwrap() & 3,
        0,
        "no motor fault"
    );
    all && answers(&mut u)
}

/// `91:2` capabilities.
pub fn capabilities() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    // OLED includes diagnostics (128), cooperative Auto (256) and numeric
    // domains (512). H44 adds PM1.0/PM10 compatibility, with no fan or serial.
    // An unavailable value is distinct from
    // an unknown property, or a request to change a read-only property.
    assert_eq!(u.get(91, 14), r#""H44""#);
    assert_eq!(u.get(91, 12), "-4004");
    assert_eq!(u.get(91, 13), "-4004");
    assert_eq!(u.get(91, 8), "-4001");
    assert_eq!(u.set(91, 8, "0"), -4003);
    assert_eq!(u.set(91, 2, "0"), -4002);
    assert_eq!(u.get(91, 60), "2");
    assert_eq!(u.set(91, 60, "1"), -4002);
    u.get(91, 2) == "4071"
}

#[test]
fn the_host_can_distinguish_absent_data_and_unsupported_commands() {
    assert!(capabilities());
    let mut u = Unit::new(Setup::default());
    if matches!(u.id, "mb3" | "za1") {
        assert_eq!(u.set(2, 6, "true"), -4003, "no ionizer");
    }
    if u.id != "meb1" {
        assert_eq!(u.set(2, 7, "true"), -4003, "no UV lamp");
    } else {
        for p in [1, 2] {
            assert_eq!(u.get(11, p), "-4001", "no cleaned-air counters on Elite");
        }
    }
}

/// `91:3` sensor fault, raised and cleared.
pub fn sensor_fault() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    let bit = |u: &mut Unit| u.get(91, 3).parse::<u32>().unwrap() & 4;
    assert_eq!(bit(&mut u), 0);
    both!(u, b => b.pms.borrow_mut().enabled = false);
    u.run(20_000);
    let raised = bit(&mut u) == 4;
    both!(u, b => b.pms.borrow_mut().enabled = true);
    u.run(3000);
    raised && bit(&mut u) == 0
}

/// `91:3` storage fault.
pub fn storage_fault() -> bool {
    let mut u = Unit::new(Setup {
        noisy_storage: true,
        ..Default::default()
    });
    u.run(8000);
    u.get(91, 3).parse::<u32>().unwrap() & 32 != 0
}

/// `91:4` running program.
pub fn running_program() -> bool {
    let mut u = Unit::new(Setup::default());
    let v = u.get(91, 4);
    v.trim_matches('"')
        .split_once(',')
        .is_some_and(|(len, crc)| len.parse::<u32>().is_ok() && crc.len() == 8)
}

/// `91:5` version and build.
pub fn version_and_build() -> bool {
    let mut u = Unit::new(Setup::default());
    is_version(&u.get(91, 5))
}

/// `91:6` controller ID.
pub fn controller_id() -> bool {
    let mut u = Unit::new(Setup::default());
    u.get(91, 6).len() == 26
}

/// `91:7` cause of the last start.
pub fn cause_of_the_last_start() -> bool {
    let mut u = Unit::new(Setup::default());
    u.get(91, 7).starts_with("\"0,")
}

/// `91:7` where the last run stopped.
pub fn where_the_last_run_stopped() -> bool {
    let mut u = Unit::new(Setup::default());
    let v = u.get(91, 7);
    v.starts_with('"') && !v.contains('-')
}

/// `91:10`, `91:11` PM1.0 and PM10.
pub fn pm1_and_pm10() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    (u.get(91, 10), u.get(91, 11)) == ("7".into(), "91".into())
}

/// `91:12` fan of the particle sensor.
pub fn fan_of_the_particle_sensor() -> bool {
    let mut u = Unit::silent(Setup {
        sensor: Some(0x42),
        ..Default::default()
    });
    both!(u, b => b.pms.borrow_mut().words[0] = 640);
    u.run(3500);
    u.on();
    u.get(91, 12) == "640"
}

/// `91:13` serial number of the particle sensor.
pub fn serial_number_of_the_particle_sensor() -> bool {
    let mut u = Unit::new(Setup {
        sensor: Some(0x43),
        ..Default::default()
    });
    u.on();
    let value = u.get(91, 13);
    assert_eq!(u.get(91, 14), r#""H43""#);
    value == r#""00000001000200030004""#
}

/// `91:14` kind of particle sensor.
pub fn kind_of_particle_sensor() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    u.get(91, 14) == "\"H44\""
}

/// `91:15` can be read independently of the factory property table.
pub fn fresh_h44_index() -> bool {
    let mut u = Unit::silent(Setup::default());
    both!(u, b => b.pms.borrow_mut().words[0] = 37);
    u.run(3500);
    u.on();
    u.get(91, 15) == "37"
}

/// The default sensor gives a relative index before it can give native
/// ppb. The nominal warm-up zero is never a measured concentration.
pub fn local_tvoc() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    for field in [16, 17] {
        assert_eq!(u.set(91, field, "500"), -4002);
    }
    assert_eq!(u.get(91, 16), "-4004");
    let estimate = u.get(91, 17);
    u.run(10_000);
    assert_eq!(u.get(91, 17), "-4004");
    match u.get(91, 16).as_str() {
        "-4004" => {
            assert_eq!(estimate, "-4004");
            false
        }
        "0" => {
            assert!(estimate.parse::<u16>().unwrap() > 0);
            true
        }
        other => panic!("unexpected local TVOC {other}"),
    }
}

/// `91:20` pairing code on the display.
pub fn pairing_code() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    u.accepts(91, 20, "\"60,00000000000,TEST\"") && u.picture_changes(2000)
}

/// `91:20` time left of a pairing window.
pub fn time_left_to_pair() -> bool {
    let mut u = Unit::new(Setup::default());
    u.on();
    u.accepts(91, 20, "\"60\"") && u.picture_changes(2000)
}

/// `91:21` identify on the display.
pub fn identify_on_the_display() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    // DMA can finish before the host sees the acknowledgement. The identify
    // image stays in display RAM while the panel itself switches off and on.
    let before = u.frame();
    if !u.accepts(91, 21, "3") {
        return false;
    }
    let mut previous = u.panel_lit();
    let mut changes = 0;
    let mut picture = false;
    for _ in 0..20 {
        u.run(100);
        let on = u.panel_lit();
        if on != previous {
            changes += 1;
            previous = on;
        }
        picture |= on && u.frame() != before;
    }
    picture && changes >= 2
}

/// `91:21` identify with a sound.
pub fn identify_with_a_sound() -> bool {
    let mut u = Unit::new(Setup::default());
    u.run(3000);
    assert!(!u.sounds(500), "a sound without a cause");
    u.accepts(91, 21, "3") && u.sounds(500)
}

/// Power, mode and the wrapping 16-bit settings generation as reported by 91:30.
fn settings(u: &mut Unit) -> [u16; 3] {
    let report = u.get(91, 30);
    let mut fields = report.trim_matches('"').split(',');
    std::array::from_fn(|_| fields.next().unwrap().parse().unwrap())
}

/// `91:33` settings on a condition.
pub fn settings_on_a_condition() -> bool {
    let mut u = Unit::new(Setup::default());
    let power = u.ids().power;
    let generation = settings(&mut u)[2];
    let write = |generation, values: &str| format!(r#""{generation},{values}""#);
    if !u.accepts(91, 33, &write(generation, "1,1")) {
        return false;
    }
    let next = generation.wrapping_add(1);
    let accepted = [1, 1, next];
    assert_eq!(settings(&mut u), accepted, "a paired write advances once");
    assert_eq!(u.set(91, 33, &write(generation, "0,0")), -4006);
    assert_eq!(settings(&mut u), accepted, "a stale request took effect");
    assert_eq!(u.set(91, 33, &write(next, "-,-")), -4005);
    if u.id == "za1" {
        assert_eq!(
            u.set(91, 33, &write(next, "0,3")),
            -4003,
            "Smartmi has no Manual"
        );
    }
    settings(&mut u) == accepted && u.get(power.0, power.1) == "true"
}

#[test]
fn conditional_settings_require_the_current_generation() {
    assert!(settings_on_a_condition());
}

#[test]
fn invalid_panel_requests_are_refused() {
    let mut u = Unit::new(Setup::default());
    let (s, p) = u.ids().light;
    let dark = if matches!(u.id, "mb3" | "za1") {
        "2"
    } else {
        "0"
    };
    u.change(s, p, dark);
    u.run(4000);
    assert!(!u.panel_lit(), "panel did not switch off");
    for bad in [
        r#""300,00000000000""#,
        r#""x,00000000000,TEST""#,
        r#""300,1234,TEST""#,
    ] {
        assert_eq!(u.set(91, 20, bad), -4005, "invalid pairing code {bad}");
    }
    assert_eq!(
        u.set(91, 21, "601"),
        -4005,
        "identify longer than ten minutes"
    );
    u.run(300);
    assert!(!u.panel_lit(), "an invalid request woke the display");
    assert!(u.accepts(91, 20, r#""60,00000000000,TEST""#));
}
