//! Independent boundary values from the three reference controller runs.
use miot_session::{
    Frame, Link, Properties,
    Value::{Bool, Int, Text},
};
use purifier::{Appliance, PolledInputs, SegmentPanel};
use purifier_boards::{BoardProfile, MB4, MB4A, RMB1};
use purifier_core::Mode;

fn running(board: &'static BoardProfile) -> Appliance<SegmentPanel> {
    let mut unit = Appliance::with_segments(board);
    assert_eq!(unit.clock_hz(0, &mut PolledInputs::new(false)), 0);
    unit.write_numeric(2, 1, Bool(true)).unwrap();
    unit
}

/// Drive each control pass with a fresh frame, covering the 60 s mean and
/// the 35.2 s worst-case downward ramp before inspecting a settled speed.
fn hold_particles(
    inputs: &mut PolledInputs,
    unit: &mut Appliance<SegmentPanel>,
    now: &mut u64,
    pm: u16,
) {
    for _ in 0..1000 {
        *now += 100;
        unit.particles(Some((*now, pm)));
        // No radio or feedback sampling is needed to advance the local curve.
        unit.clock_hz(*now, inputs);
    }
}

#[test]
fn pm_sweeps_in_both_directions() {
    // Normalized RPM from the 388–2000 and 420–1896 spans using the
    // common PM2.5 anchors at 0, 20, 35, 55, 100 and 150 µg/m³.
    let points = [
        (0, 388, 420),
        (10, 670, 678),
        (20, 952, 936),
        (21, 974, 956),
        (35, 1279, 1236),
        (36, 1286, 1242),
        (55, 1410, 1356),
        (56, 1414, 1360),
        (74, 1493, 1432),
        (75, 1498, 1436),
        (100, 1607, 1536),
        (101, 1615, 1543),
        (115, 1725, 1644),
        (116, 1733, 1651),
        (125, 1804, 1716),
        (149, 1992, 1889),
        (150, 2000, 1896),
        (151, 2000, 1896),
        (249, 2000, 1896),
        (250, 2000, 1896),
    ];
    // One percent of the reference span, rounded in RPM. A difference of
    // exactly that size must move the accepted target, so allow one RPM less.
    for (profile, lite, dead_band_rpm, expected_74_hz) in [
        (&MB4, false, 16, 373),
        (&MB4A, false, 16, 373),
        (&RMB1, true, 15, 358),
    ] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        let mut now = 0;
        hold_particles(&mut inputs, &mut unit, &mut now, 74);
        assert_eq!(unit.clock_hz(now, &mut inputs), expected_74_hz);
        // A 1 µg/m³ rise here changes the ideal target by 5 RPM on 3C
        // and 4 RPM on 4 Lite. Both changes are inside the dead band.
        hold_particles(&mut inputs, &mut unit, &mut now, 75);
        assert_eq!(unit.clock_hz(now, &mut inputs), expected_74_hz);

        let tolerance = dead_band_rpm - 1;
        for (pm, three_c_rpm, lite_rpm) in points.into_iter().chain(points.into_iter().rev()) {
            let target = if lite { lite_rpm } else { three_c_rpm };
            let expected = (target - tolerance) / 4..=(target + tolerance) / 4;
            hold_particles(&mut inputs, &mut unit, &mut now, pm);
            let measured = unit.clock_hz(now, &mut inputs);
            assert!(
                expected.contains(&measured),
                "{} at {pm} µg/m³: {measured} Hz, expected {expected:?}",
                profile.protocol.radio_id,
            );
        }
    }
}

#[test]
fn favorite_range_and_rejected_writes() {
    for profile in [&MB4, &MB4A] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        unit.write_numeric(2, 4, Int(2)).unwrap();
        for (rpm, hz) in [(300, 75), (1300, 325), (2000, 500), (2200, 550)] {
            unit.write_numeric(9, 3, Int(rpm)).unwrap();
            assert_eq!(unit.clock_hz(0, &mut inputs), hz);
        }
        for rpm in [299, 2201] {
            assert_eq!(unit.write_numeric(9, 3, Int(rpm)), Err(-4003));
            assert_eq!(unit.clock_hz(0, &mut inputs), 550);
        }
        assert_eq!(unit.read_numeric(2, 2), Ok(Text("null")));
        assert_eq!(unit.read_numeric(3, 1), Err(-4005));
    }
    let mut inputs = PolledInputs::new(false);
    let mut unit = running(&RMB1);
    unit.write_numeric(2, 4, Int(2)).unwrap();
    for (i, hz) in [
        105, 130, 155, 180, 205, 230, 254, 279, 305, 329, 355, 379, 405, 448, 474,
    ]
    .into_iter()
    .enumerate()
    {
        unit.write_numeric(9, 11, Int(i as i32)).unwrap();
        assert_eq!(unit.clock_hz(0, &mut inputs), hz);
    }
    assert_eq!(unit.write_numeric(9, 11, Int(15)), Err(-4005));
    assert_eq!(unit.clock_hz(0, &mut inputs), 474);
}

#[test]
fn interlocks_take_priority_over_lock_and_remote_commands() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        unit.set_cloud(true);
        unit.write_numeric(8, 1, Bool(true)).unwrap();
        let settings = unit.settings();
        unit.release(0, 200);
        unit.release(1, 200);
        assert_eq!(unit.settings(), settings);
        unit.contact(true);
        assert_eq!(unit.take_event(), Some((9, 3)));
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        unit.contact(false);
        assert_eq!(unit.clock_hz(0, &mut inputs), 0);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert!(unit.clock_hz(0, &mut inputs) > 0);
        unit.stall();
        assert_eq!(unit.take_event(), Some((9, 1)));
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(unit.clock_hz(0, &mut inputs), 0);
    }
}

#[test]
fn only_a_new_feedback_edge_renews_the_running_deadline() {
    for board in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(board);
        let mut inputs = PolledInputs::new(true);
        inputs.drive_hz(&mut unit, 100, true);
        inputs.drive_hz(&mut unit, 101, false);
        inputs.drive_hz(&mut unit, 6000, true);
        inputs.drive_hz(&mut unit, 12000, true);
        assert!(unit.clock_hz(12_000, &mut inputs) > 0);
        inputs.drive_hz(&mut unit, 12001, true);
        assert!(!unit.settings().power);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(unit.clock_hz(12_001, &mut inputs), 0);
        unit.release(0, 100);
        assert!(unit.clock_hz(12_001, &mut inputs) > 0);
    }
}

#[test]
fn combined_key_and_separate_keys_have_different_hold_actions() {
    let mut unit = running(&MB4);
    unit.release(0, 200);
    assert_eq!(unit.settings().mode, Mode::Sleep);
    unit.release(1, 200);
    assert_eq!(unit.settings().brightness, 3);
    unit.release(0, 3000);
    assert!(!unit.settings().power);
    let mut later = running(&MB4A);
    later.release(1, 4600);
    assert!(!later.settings().child_lock);
    later.release(1, 5300);
    assert!(later.settings().child_lock);
    later.release(1, 5300);
    assert!(!later.settings().child_lock);
    let mut lite = running(&RMB1);
    lite.write_numeric(13, 2, Int(0)).unwrap();
    assert_eq!(lite.display().ram, [0; 14]);
    lite.release(1, 200);
    assert_eq!(lite.settings().mode, Mode::Auto);
    assert_eq!(lite.display().level, 1);
    lite.release(1, 200);
    assert_eq!(lite.settings().mode, Mode::Sleep);
    lite.release(0, 200);
    assert!(!lite.settings().power);
    assert!(lite.display().on);
}

fn receive(
    link: &mut Link,
    unit: &mut Appliance<SegmentPanel>,
    now: u64,
    bytes: &[u8],
) -> Option<Frame> {
    bytes.iter().find_map(|&byte| link.receive(byte, now, unit))
}

#[test]
fn only_polled_commands_are_accepted_and_updates_remain_unavailable() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let mut inputs = PolledInputs::new(false);
        let mut link = Link::new(unit.identity());
        assert!(receive(&mut link, &mut unit, 0, b"down set_properties 2 1 true\r").is_none());
        assert_eq!(unit.clock_hz(0, &mut inputs), 0);
        assert!(link.poll(0).unwrap().as_bytes().starts_with(b"model "));
        for _ in 0..3 {
            receive(&mut link, &mut unit, 1, b"ok\r").unwrap();
        }
        receive(&mut link, &mut unit, 2, b"offline\r");
        let mut now = 0;
        for cmd in [
            "down update_fw",
            "down update_fw auto",
            "down update_fw force",
        ] {
            now += 500;
            assert_eq!(link.poll(now).unwrap().as_bytes(), b"get_down\r");
            let reply =
                receive(&mut link, &mut unit, now + 1, format!("{cmd}\r").as_bytes()).unwrap();
            assert_eq!(reply.as_bytes(), b"error \"command error\" -5001\r");
            receive(&mut link, &mut unit, now + 2, b"ok\r");
        }
        assert_eq!(unit.clock_hz(now + 2, &mut inputs), 0);
    }
}

#[test]
fn an_interlock_ends_the_temporary_display_wake() {
    for stall in [false, true] {
        let mut unit = running(&RMB1);
        unit.write_numeric(13, 2, Int(0)).unwrap();
        unit.release(1, 200);
        assert_eq!(unit.display().level, 1);
        if stall {
            unit.stall();
        } else {
            unit.contact(true);
            unit.contact(false);
        }
        unit.release(0, 200);
        assert!(unit.settings().power);
        assert_eq!(unit.display().ram, [0; 14]);
        unit.release(1, 200);
        assert_eq!(unit.settings().mode, Mode::Auto);
        assert_eq!(unit.display().level, 1);
    }
}

#[test]
fn a_key_pressed_behind_an_open_contact_is_not_a_restart() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        unit.contact(true);
        unit.sample_keys(100, [true, false]);
        unit.contact(false);
        unit.sample_keys(200, [true, false]);
        unit.sample_keys(300, [false, false]);
        assert_eq!(unit.clock_hz(300, &mut inputs), 0);
        unit.sample_keys(400, [true, false]);
        unit.sample_keys(600, [false, false]);
        assert!(unit.clock_hz(600, &mut inputs) > 0);
    }
}

#[test]
fn filter_life_starts_volatile_and_only_the_lite_accepts_reset() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let filter = |u: &Appliance<SegmentPanel>| [1, 3, 4].map(|p| u.read_numeric(4, p));
        if profile == &RMB1 {
            assert_eq!(filter(&unit), [Ok(Int(0)), Ok(Int(1000)), Ok(Int(0))]);
            assert_eq!(unit.write_numeric(4, 3, Int(15)), Err(-4002));
            unit.action(4, 1).unwrap();
            assert_eq!(filter(&unit), [Ok(Int(100)), Ok(Int(0)), Ok(Int(291))]);
            assert_eq!(
                Appliance::with_segments(profile).read_numeric(4, 1),
                Ok(Int(0))
            );
        } else {
            assert_eq!(filter(&unit), [Ok(Int(100)), Ok(Int(0)), Err(-4005)]);
            assert_eq!(unit.write_numeric(4, 3, Int(15)), Err(-4006));
            assert_eq!(unit.action(4, 1), Err(-4006));
        }
    }
}

#[test]
fn feedback_follows_the_rotor_across_power_transitions() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        unit.sample_feedback(0, 0);
        unit.sample_feedback(1000, 0);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(0)));
        unit.sample_feedback(2000, 212);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(848)));
        unit.contact(true);
        assert_eq!(unit.clock_hz(2000, &mut inputs), 0);
        unit.sample_feedback(3000, 44);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(176)));
        unit.sample_feedback(4000, 0);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(0)));
    }
}

#[test]
fn reported_particle_warmup_never_enters_control_or_hides_expiry() {
    for (profile, ms) in [(&MB4, 22_120), (&MB4A, 12_220)] {
        let mut unit = running(profile);
        let mut inputs = PolledInputs::new(false);
        for now in (100..ms).step_by(100) {
            unit.particles(Some((now, 74)));
            unit.sample_feedback(now, 0);
            unit.clock_hz(now, &mut inputs);
        }
        unit.sample_feedback(ms - 1, 0);
        assert_eq!(unit.report_value(3, 4), Ok(Int(20)));
        assert_eq!(unit.read_numeric(3, 4), Ok(Int(74)));
        // 20 µg/m³ would hold a 3C at 212 Hz. Both revisions are already
        // above that speed, even when the radio is still reporting 20.
        assert!(unit.clock_hz(ms - 1, &mut inputs) > 212);

        unit.particles(None);
        assert_eq!(unit.read_numeric(3, 4), Err(-4004));
        unit.sample_feedback(ms, 0);
        assert_eq!(unit.report_value(3, 4), Err(-4004));
        unit.particles(Some((ms, 74)));
        assert_eq!(unit.report_value(3, 4), Ok(Int(74)));
    }
}

#[test]
fn radio_region_and_countdown_do_not_authorize_a_restart() {
    let mut unit = Appliance::with_segments(&RMB1);
    for (code, value) in [
        ("US", 1),
        ("EU", 2),
        ("CN", 86),
        ("TH", 66),
        ("IN", 91),
        ("UK", 44),
        ("KR", 82),
        ("TW", 886),
        ("RO", 0),
        ("GB", 0),
        ("JP", 0),
    ] {
        unit.set_country(code);
        assert_eq!(unit.read_numeric(9, 10), Ok(Int(value)));
        if value > 0 {
            unit.write_numeric(9, 10, Int(value)).unwrap();
        }
        unit.write_numeric(9, 10, Int(44)).unwrap();
        assert_eq!(unit.read_numeric(9, 10), Ok(Int(value)));
    }
    for unknown in [0, 3, 7, 33, 40, 49, 81, 852] {
        assert_eq!(unit.write_numeric(9, 10, Int(unknown)), Err(-4005));
    }
    assert_eq!(unit.read_numeric(1, 5), Err(-4003));
    assert_eq!(unit.write_numeric(11, 4, Int(-1)), Err(-4005));
    assert_eq!(unit.write_numeric(11, 4, Int(65536)), Err(-4005));
    for (profile, service, interval) in [(&MB4, 9, 2), (&MB4A, 9, 2), (&RMB1, 11, 10)] {
        let mut unit = Appliance::with_segments(profile);
        let mut inputs = PolledInputs::new(false);
        unit.sample_feedback(0, 0);
        unit.write_numeric(service, 4, Int(123)).unwrap();
        unit.sample_feedback(interval * 1000, 0);
        assert_eq!(
            unit.read_numeric(service, 4),
            Ok(Int(123 - interval as i32))
        );
        unit.sample_feedback(130_000, 0);
        assert_eq!(unit.read_numeric(service, 4), Ok(Int(0)));
        assert_eq!(unit.clock_hz(130_000, &mut inputs), 0);
    }
}

/// Deterministic radio peer. Every command uses a real downlink slot, and
/// every returned frame passes back through the session's ACK handling.
struct Radio {
    inputs: PolledInputs,
    link: Link,
    reports: miot_session::Reports<Appliance<SegmentPanel>>,
    unit: Appliance<SegmentPanel>,
    now: u64,
    cloud: bool,
    pm25: Option<u16>,
    lines: Vec<(u64, String)>,
    drop_filter_ack: bool,
    drop_off_acks: usize,
    drop_clock_reply: bool,
    drop_particle_ack: bool,
}

impl Radio {
    fn new(profile: &'static BoardProfile, cloud: bool) -> Self {
        let unit = Appliance::with_segments(profile);
        Self {
            inputs: PolledInputs::new(false),
            link: unit.radio_link(),
            reports: miot_session::Reports::new(&unit),
            unit,
            now: 0,
            cloud,
            pm25: None,
            lines: Vec::new(),
            drop_filter_ack: false,
            drop_off_acks: 0,
            drop_clock_reply: false,
            drop_particle_ack: false,
        }
    }

    fn advance(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            if self.now.is_multiple_of(100)
                && let Some(pm) = self.pm25
            {
                self.unit.particles(Some((self.now, pm)));
            }
            self.unit.sample_feedback(self.now, 0);
            self.unit.clock_hz(self.now, &mut self.inputs);
            let mut frame = self.reports.poll(&mut self.link, self.now, &mut self.unit);
            while let Some(out) = frame {
                let line = std::str::from_utf8(out.as_bytes()).unwrap().trim_end();
                self.lines.push((self.now, line.to_owned()));
                if line.starts_with("properties_changed")
                    && line.contains(" 91 11 ")
                    && std::mem::take(&mut self.drop_particle_ack)
                {
                    break;
                }
                if line == "properties_changed 2 1 false" && self.drop_off_acks > 0 {
                    self.drop_off_acks -= 1;
                    break;
                }
                if line.starts_with("properties_changed 4 1 ")
                    && std::mem::take(&mut self.drop_filter_ack)
                {
                    break;
                }
                let reply = match line {
                    "get_down" => "down none",
                    "mac" => "020000000001",
                    "country_code" if self.cloud => "country_code EU",
                    "country_code" => "US",
                    "net" if self.cloud => "cloud",
                    "net" => "offline",
                    "time" if self.drop_clock_reply => break,
                    "time" => "0",
                    other => {
                        assert!(!other.starts_with("set_mcu_auto_ota"));
                        "ok"
                    }
                };
                frame = reply.bytes().chain(*b"\r").find_map(|byte| {
                    self.reports
                        .receive(&mut self.link, byte, self.now, &mut self.unit)
                });
            }
            self.now += 10;
        }
    }

    fn notices(&mut self) -> Vec<String> {
        self.lines
            .drain(..)
            .map(|(_, line)| line)
            .filter(|s| s.starts_with("properties_changed") || s.starts_with("event_occured"))
            .collect()
    }
}

#[test]
fn startup_polls_fit_the_radio_boot_phase() {
    for (profile, announce, early_polls) in [
        (&MB4, 2270, &[][..]),
        (&MB4A, 2290, &[][..]),
        (&RMB1, 2290, &[50, 560, 1070, 1580, 2090][..]),
    ] {
        let mut radio = Radio::new(profile, false);
        radio.advance(3000);
        let (at, model) = radio
            .lines
            .iter()
            .find(|(_, line)| line.starts_with("model "))
            .unwrap();
        assert_eq!(*at, announce);
        assert_eq!(model, &format!("model {}", profile.protocol.radio_id));
        let preamble: Vec<_> = radio
            .lines
            .iter()
            .take_while(|(at, _)| *at < announce)
            .map(|(at, line)| {
                assert_eq!(line, "get_down");
                *at
            })
            .collect();
        assert_eq!(preamble, early_polls);
    }
}

#[test]
fn lite_network_queries_keep_the_pending_poll_deadline() {
    let mut radio = Radio::new(&RMB1, false);
    radio.advance(6000);
    let network = radio
        .lines
        .iter()
        .position(|(_, line)| line == "net")
        .unwrap();
    let [(before, poll), (_, _), (after, next_poll)] = &radio.lines[network - 1..=network + 1]
    else {
        unreachable!()
    };
    assert_eq!(
        (poll.as_str(), next_poll.as_str()),
        ("get_down", "get_down")
    );
    assert_eq!(after - before, 200);
}

#[test]
fn missing_clock_reply_leaves_room_for_command_polls() {
    for profile in [&MB4, &MB4A] {
        let mut radio = Radio::new(profile, false);
        radio.drop_clock_reply = true;
        radio.advance(31_000);

        let &(at, ref line) = radio.lines.iter().find(|(_, line)| line == "time").unwrap();
        assert_eq!(line, "time");
        let &(poll_at, _) = radio
            .lines
            .iter()
            .find(|(t, line)| *t > at && line == "get_down")
            .unwrap();
        assert_eq!(poll_at - at, 100);
    }
}

#[test]
fn lite_power_and_filter_reports_use_separate_idle_slots() {
    let mut radio = Radio::new(&RMB1, true);
    radio.advance(7000);
    radio.notices();

    radio.unit.sample_feedback(radio.now, 0);
    radio.unit.write_numeric(2, 1, Bool(true)).unwrap();
    radio.unit.action(4, 1).unwrap();
    assert!(radio.unit.clock_hz(radio.now, &mut radio.inputs) > 0);
    radio.advance(500);
    assert!(radio.notices().is_empty());
    radio.advance(40);
    assert_eq!(radio.notices(), ["properties_changed 2 1 true 2 2 0"]);
    radio.advance(10);
    assert_eq!(
        radio.notices(),
        ["properties_changed 4 1 100 4 3 0 4 4 291"]
    );
}

#[test]
fn lite_filter_revalidation_confirms_the_group_after_poll_overlap() {
    for missing_ack in [false, true] {
        let mut radio = Radio::new(&RMB1, true);
        radio.advance(7000);
        radio.notices();
        radio.drop_filter_ack = missing_ack;
        radio.unit.contact(true);
        radio.unit.contact(false);
        radio.unit.write_numeric(2, 1, Bool(true)).unwrap();
        radio.advance(2400);

        let filter = "properties_changed 4 1 0 4 3 1000 4 4 0";
        let filter_times: Vec<_> = radio
            .lines
            .iter()
            .filter_map(|(at, line)| (line == filter).then_some(*at))
            .collect();
        let first = filter_times[0];
        let poll = radio
            .lines
            .iter()
            .rev()
            .find(|(at, line)| *at < first && line == "get_down")
            .unwrap();
        assert_eq!(first - poll.0, 40);
        assert_eq!(filter_times.len(), 2 + usize::from(missing_ack));
        if missing_ack {
            assert_eq!(filter_times[1] - first, 1000);
        }
        let [acked, confirmation] = filter_times[filter_times.len() - 2..] else {
            unreachable!()
        };
        assert_eq!(confirmation - acked, 240);

        let mut notices = radio.notices().into_iter();
        assert_eq!(
            notices.next().as_deref(),
            Some("properties_changed 2 1 true 2 2 0")
        );
        assert!(notices.all(|line| line == filter));
    }
}

#[test]
fn cloud_snapshots_retain_field_order_and_network_cadence() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut radio = Radio::new(profile, true);
        let lite = profile == &RMB1;
        radio.pm25 = Some(74);
        if lite {
            radio.unit.environment(Some((22, 47)));
        }
        radio.advance(12_000);
        let count = |command: &str| radio.lines.iter().filter(|(_, s)| s == command).count();
        assert_eq!(radio.lines[0].1 == "get_down", lite);
        assert_eq!(count("country_code"), usize::from(profile != &MB4));
        assert_eq!(count("mac"), usize::from(!lite));
        assert_eq!(count("net"), if lite { 1 } else { 5 });
        if lite {
            assert_eq!(radio.unit.read_numeric(9, 10), Ok(Int(2)));
            assert_eq!(
                radio.notices(),
                [
                    r#"properties_changed 2 1 false 2 4 0 3 4 74 6 1 true 3 7 22 3 1 47 8 1 false 9 11 14 4 1 0 4 3 1000 13 2 2 14 1 1 1 5 """#
                ]
            );
            radio.unit.environment(Some((23, 48)));
            radio.advance(500);
            assert_eq!(radio.notices(), ["properties_changed 3 7 23 3 1 48"]);
        } else {
            assert_eq!(
                radio.notices(),
                ["properties_changed 2 1 false 2 4 0 9 3 2000 3 4 20 4 1 100 4 3 0 8 1 false 6 1 true 7 1 true 7 2 8";
                    2]
            );
            radio.advance(20_000);
            assert!(radio.lines.iter().any(|(_, line)| line == "time"));
            assert_eq!(radio.notices(), ["properties_changed 3 4 74"]);
        }
    }
}

#[test]
fn online_and_offline_contact_notifications_keep_their_wire_order() {
    for profile in [&MB4, &MB4A, &RMB1] {
        for cloud in [false, true] {
            let lite = profile == &RMB1;
            let mut radio = Radio::new(profile, cloud);
            radio.advance(23_000);
            radio.notices();
            radio.unit.contact(true);
            radio.advance(500);
            assert!(radio.notices().is_empty());
            radio.unit.contact(false);
            radio.unit.write_numeric(2, 1, Bool(true)).unwrap();
            radio.advance(1000);
            if lite && !cloud {
                assert!(radio.notices().is_empty());
                assert_eq!(radio.unit.read_numeric(9, 10), Ok(Int(1)));
            } else if lite {
                assert_eq!(
                    radio.notices(),
                    [
                        "properties_changed 2 1 true 2 2 0",
                        "properties_changed 4 1 0 4 3 1000 4 4 0",
                        "properties_changed 4 1 0 4 3 1000 4 4 0",
                    ]
                );
            } else {
                assert_eq!(radio.notices(), ["properties_changed 2 1 true 2 4 0"]);
            }
            radio.unit.contact(true);
            assert_eq!(radio.unit.clock_hz(radio.now, &mut radio.inputs), 0);
            radio.advance(1000);
            let off = "properties_changed 2 1 false";
            let event = "event_occured 9 3";
            if lite && !cloud {
                assert!(radio.notices().is_empty());
                radio.cloud = true;
                radio.advance(6000);
                assert!(!radio.notices().iter().any(|s| s == event));
            } else if lite {
                assert_eq!(radio.notices(), [event, off]);
            } else {
                assert_eq!(radio.notices(), [off, event]);
            }
        }
    }
}

#[test]
fn missing_off_acks_do_not_delay_contact_or_stall_events() {
    let off = "properties_changed 2 1 false";
    let mut failures = Vec::new();
    for profile in [&MB4, &MB4A] {
        for stalled in [false, true] {
            let mut radio = Radio::new(profile, false);
            radio.advance(23_000);
            radio.unit.write_numeric(2, 1, Bool(true)).unwrap();
            radio.advance(1000);
            assert_eq!(radio.notices(), ["properties_changed 2 1 true 2 4 0"]);
            assert!(radio.unit.clock_hz(radio.now, &mut radio.inputs) > 0);

            radio.drop_off_acks = 2;
            let event = if stalled {
                radio.unit.stall();
                "event_occured 9 1"
            } else {
                radio.unit.contact(true);
                "event_occured 9 3"
            };
            assert_eq!(radio.unit.clock_hz(radio.now, &mut radio.inputs), 0);
            radio.advance(3000);
            let notices = radio.notices();
            if notices != [off, event, off, off] {
                failures.push((profile.protocol.radio_id, event, notices));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "late interlock notifications: {failures:?}"
    );
}

#[test]
fn missing_filter_ack_retries_only_the_unconfirmed_frame() {
    let mut radio = Radio::new(&RMB1, true);
    radio.advance(7000);
    radio.notices();
    radio.drop_filter_ack = true;
    radio.unit.write_numeric(2, 1, Bool(true)).unwrap();
    radio.advance(700);
    let filter = "properties_changed 4 1 0 4 3 1000 4 4 0";
    assert_eq!(
        radio.notices(),
        ["properties_changed 2 1 true 2 2 0", filter]
    );
    radio.unit.environment(Some((23, 48)));
    radio.advance(2300);
    assert_eq!(
        radio.notices(),
        [filter, "properties_changed 3 7 23 3 1 48"]
    );
    radio.unit.action(4, 1).unwrap();
    radio.advance(1000);
    assert_eq!(
        radio.notices(),
        ["properties_changed 4 1 100 4 3 0 4 4 291"]
    );
}

#[test]
fn switching_particle_sensors_replaces_both_auto_inputs() {
    use drv_pms::{Kind, Reading, encode};
    for (board, fine, derived, direct) in [
        (&MB4, 238, 401, 500),
        (&MB4A, 238, 401, 500),
        (&RMB1, 234, 384, 474),
    ] {
        let mut unit = running(board);
        let mut inputs = PolledInputs::new(false);
        let mut now = 0;
        for (kind, status, expected) in [
            (Kind::H44, 0xf1, derived),
            (Kind::H43, 0, fine),
            (Kind::H44, 0, direct),
            (Kind::H42, 0, fine),
        ] {
            let mut words = [0; 13];
            words[1] = if kind == Kind::H42 { 33 } else { 20 };
            words[2] = 80;
            words[3] = 42;
            words[12] = status;
            let bytes = encode(Reading::from_words(kind, words));
            for _ in 0..400 {
                now += 100;
                for byte in bytes {
                    unit.particles(inputs.particles(now, Some(byte)));
                }
                unit.clock_hz(now, &mut inputs);
            }
            assert_eq!(unit.read_numeric(3, 4), Ok(Int(20)), "{kind:?}");
            assert_eq!(unit.clock_hz(now, &mut inputs), expected, "{kind:?}");
        }
    }
}

#[test]
fn the_particle_extension_tracks_the_installed_sensor_and_expires_with_the_link() {
    use drv_pms::{Kind, Reading, encode};
    use miot_session::{code, numeric};
    for board in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(board);
        let mut inputs = PolledInputs::new(false);
        unit.sample_feedback(10, 0);
        let mut confirmed = unit.clone();
        let mut reports = miot_session::Reports::new(&confirmed);
        assert!(unit.report_fields().iter().all(|&(s, _)| s != 91));
        let identity = unit.identity();
        let response = numeric::reply("down get_properties 91 1", &mut unit, &identity).unwrap();
        assert_eq!(response.as_bytes(), b"result 91 1 0 1\r");
        // The same two particle readings are notifiable on OLED and segment panels.
        let notified = unit
            .report_fields()
            .iter()
            .copied()
            .filter(|&(s, _)| s == 91)
            .collect::<Vec<_>>();
        assert_eq!(notified, [(91, 10), (91, 11)]);
        for (i, (kind, word, index)) in [
            (Kind::H42, 0, None),
            (Kind::H43, 80, None),
            (Kind::H44, 80, Some(39)),
            (Kind::H43, 80, None),
            (Kind::H42, 0, None),
        ]
        .into_iter()
        .enumerate()
        {
            let now = 11 + i as u64;
            let mut fields = [0; 13];
            fields[1] = 20;
            fields[2] = word;
            fields[12] = u16::from(kind == Kind::H44);
            for byte in encode(Reading::from_words(kind, fields)) {
                inputs.sample_particles(&mut unit, now, Some(byte));
            }
            let mass = (kind != Kind::H43)
                .then_some(Int(word.into()))
                .ok_or(code::FAILED);
            assert_eq!(unit.read_numeric(91, 11), mass);
            assert_eq!(
                unit.read_numeric(91, 15),
                index.map(Int).ok_or(code::FAILED)
            );
            assert!(unit.read_numeric(3, 8).is_err());
            let fields = unit.report_plan(&confirmed).unwrap().fields;
            let frame = reports.numeric_changes(&unit, fields, Properties::report_value);
            if let Some(frame) = frame {
                let line = std::str::from_utf8(frame.as_bytes()).unwrap();
                assert_eq!(line.contains(" 91 11 "), mass.is_ok(), "{line}");
                assert_eq!(line.contains(" 91 10 "), mass.is_ok(), "{line}");
            } else {
                assert_eq!(mass, Err(code::FAILED), "lost an available reading");
            }
            confirmed = unit.clone();
            reports = miot_session::Reports::new(&confirmed);
        }
        unit.sample_feedback(3010, 0);
        assert!(unit.report_fields().iter().all(|&(s, _)| s != 91));
        inputs.sample_particles(&mut unit, 5015, None);
        assert_eq!(unit.read_numeric(91, 11), Err(code::FAILED));
        assert_eq!(unit.read_numeric(91, 2), Ok(Int(256)));
    }
}

impl Radio {
    fn probe(&mut self) {
        let identity = self.unit.identity();
        miot_session::numeric::reply("down get_properties 91 1", &mut self.unit, &identity)
            .unwrap();
    }

    fn sample_pm10(&mut self, mass: u16) {
        let mut words = [0; 13];
        words[1] = 33;
        words[2] = mass;
        for byte in drv_pms::encode(drv_pms::Reading::from_words(drv_pms::Kind::H42, words)) {
            self.inputs
                .sample_particles(&mut self.unit, self.now, Some(byte));
        }
    }

    #[track_caller]
    fn expect_particle_report(&mut self) {
        let reports = self.notices();
        assert!(
            reports.iter().any(|line| line.contains(" 91 11 80")),
            "{reports:?}"
        );
    }
}

#[test]
fn particle_reports_resume_after_renegotiation_with_the_same_measurement() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut radio = Radio::new(profile, false);
        radio.advance(7000);
        radio.probe();
        radio.sample_pm10(80);
        radio.advance(1000);
        radio.expect_particle_report();
        // Keep the delivery object and its ACK history across a silent radio gap.
        radio.now += 4000;
        radio.unit.sample_feedback(radio.now, 0);
        radio.sample_pm10(80);
        assert!(radio.unit.report_fields().iter().all(|&(s, _)| s != 91));
        radio.probe();
        radio.advance(1200);
        radio.expect_particle_report();
        radio.advance(1000);
        assert!(!radio.notices().iter().any(|line| line.contains(" 91 11 ")));
        // A sample can expire and return between two reporting slots.
        radio.advance(2810);
        radio
            .inputs
            .sample_particles(&mut radio.unit, radio.now, None);
        radio.sample_pm10(80);
        radio.advance(1200);
        radio.expect_particle_report();
    }
}

#[test]
fn particle_retry_keeps_its_field_across_a_cloud_transition() {
    let mut radio = Radio::new(&RMB1, true);
    radio.advance(7000);
    radio.probe();
    radio.sample_pm10(80);
    radio.advance(1000);
    radio.expect_particle_report();
    radio.drop_particle_ack = true;
    radio.sample_pm10(81);
    radio.advance(10);
    assert!(!radio.drop_particle_ack);
    radio.notices();
    radio.cloud = false;
    radio.unit.set_cloud(false);
    radio.sample_pm10(80);
    radio.advance(1500);
    radio.expect_particle_report();
}

#[test]
fn candidate_identity_and_diagnostics_are_read_only_before_negotiation() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let id = unit.identity();
        let reply = miot_session::numeric::reply(
            "down get_properties 91 2 91 3 91 4 91 13 91 40 91 50",
            &mut unit,
            &id,
        )
        .unwrap();
        assert_eq!(
            reply.as_bytes(),
            b"result 91 2 0 256 91 3 0 0 91 4 -4004 91 13 -4004 91 40 -4004 91 50 -4004\r"
        );
        let reply = miot_session::numeric::reply(
            "down set_properties 91 4 1 91 5 1 91 13 1 91 43 \"11011ed0\"",
            &mut unit,
            &id,
        )
        .unwrap();
        assert_eq!(
            reply.as_bytes(),
            b"result 91 4 -4002 91 5 -4002 91 13 -4002 91 43 -4003\r"
        );
        assert!(!reply.accepted_set());
        assert!(unit.report_fields().iter().all(|&(s, _)| s != 91));
    }
}

#[test]
fn segment_fault_mask_distinguishes_silence_from_missing_hardware() {
    for (profile, absent) in [(&MB4, 4), (&MB4A, 4), (&RMB1, 12)] {
        let mut unit = Appliance::with_segments(profile);
        unit.sample_feedback(4999, 0);
        assert_eq!(unit.read_numeric(91, 3), Ok(Int(0)));
        unit.sample_feedback(5000, 0);
        assert_eq!(unit.read_numeric(91, 3), Ok(Int(absent)));
        unit.environment(Some((0, 0)));
        unit.particles(Some((5000, 0)));
        assert_eq!(unit.read_numeric(91, 3), Ok(Int(0)));
        unit.stall();
        assert_eq!(unit.read_numeric(91, 3), Ok(Int(2)));
        unit.environment(None);
        unit.sample_feedback(9999, 0);
        assert_eq!(unit.read_numeric(91, 3), Ok(Int(2)));
        unit.sample_feedback(10000, 0);
        assert_eq!(unit.read_numeric(91, 3), Ok(Int(2 | absent)));
    }
}

#[test]
fn candidate_metadata_survives_a_radio_poll_without_changing_the_factory_handshake() {
    for (profile, revision) in [(&MB4, "0006"), (&MB4A, "0012"), (&RMB1, "0058")] {
        let mut unit = Appliance::with_segments(profile);
        unit.set_running_image(43776, 0x0012_abcd);
        let mut link = Link::new(unit.identity());
        assert!(link.poll(0).unwrap().as_bytes().starts_with(b"model "));
        assert_eq!(
            receive(&mut link, &mut unit, 1, b"ok\r")
                .unwrap()
                .as_bytes(),
            format!("mcu_version {revision}\r").as_bytes()
        );
        for _ in 0..2 {
            receive(&mut link, &mut unit, 1, b"ok\r").unwrap();
        }
        receive(&mut link, &mut unit, 2, b"offline\r");
        assert_eq!(link.poll(500).unwrap().as_bytes(), b"get_down\r");
        let answer = receive(
            &mut link,
            &mut unit,
            501,
            b"down get_properties 91 4 91 5\r",
        )
        .unwrap();
        let build = option_env!("FIRMWARE_BUILD")
            .and_then(|hex| u32::from_str_radix(hex, 16).ok())
            .unwrap_or_default();
        assert_eq!(
            answer.as_bytes(),
            format!(
                "result 91 4 0 \"43776,0012abcd\" 91 5 0 \"{}+{build:08x}\"\r",
                env!("CARGO_PKG_VERSION")
            )
            .as_bytes()
        );
        assert!(unit.report_fields().iter().all(|&(s, _)| s != 91));

        let mut query = String::from("down get_properties 91 1");
        query.push_str(&" 91 5".repeat(31));
        let id = unit.identity();
        let response = miot_session::numeric::reply(&query, &mut unit, &id).unwrap();
        assert_eq!(response.as_bytes(), b"error \"command error\" -5001\r");
        assert!(unit.report_fields().iter().all(|&(s, _)| s != 91));
    }
}
