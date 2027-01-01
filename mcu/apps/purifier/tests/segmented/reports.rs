//! Cloud and offline schedules, retry order and packet grouping.
use super::*;

/// Deterministic radio peer. Every command uses a real downlink slot, and
/// every returned frame passes back through the session's ACK handling.
struct Radio {
    inputs: Polling,
    link: Link,
    reports: miot_session::Reports<Appliance<Numeric>>,
    unit: Appliance<Numeric>,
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
            inputs: Polling::new(false),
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
            self.unit.demand_rpm(self.now, &mut self.inputs, true);
            let mut frame = self.inputs.service_radio(
                &mut self.link,
                &mut self.reports,
                None,
                self.now,
                &mut self.unit,
            );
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
                    self.inputs.service_radio(
                        &mut self.link,
                        &mut self.reports,
                        Some(byte),
                        self.now,
                        &mut self.unit,
                    )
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
    assert!(
        radio
            .unit
            .demand_rpm(radio.now, &mut radio.inputs, true)
            .is_some()
    );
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
            assert_eq!(
                radio.unit.demand_rpm(radio.now, &mut radio.inputs, true),
                None
            );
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
            assert!(
                radio
                    .unit
                    .demand_rpm(radio.now, &mut radio.inputs, true)
                    .is_some()
            );

            radio.drop_off_acks = 2;
            let event = if stalled {
                radio.unit.stall();
                "event_occured 9 1"
            } else {
                radio.unit.contact(true);
                "event_occured 9 3"
            };
            assert_eq!(
                radio.unit.demand_rpm(radio.now, &mut radio.inputs, true),
                None
            );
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
