//! One radio contract, exercised through the real request and reply adapters.
//! Inputs and expected codes stay independent of the property dispatch tables.
use super::{
    MB4, MB4A, RMB1,
    numeric_radio::Peer,
    radio::{OLED, Radio},
};
use drv_pms::{Kind, Reading, encode};
use link_service::{CommissioningAnswer, FwVersion, Identity, LastStop};

const EMPTY: &str = "result 91 10 -4004 91 11 -4004 91 12 -4004 91 15 -4004\r";
const ZERO: &str = "result 91 10 0 0 91 11 0 0 91 12 0 0 91 15 -4004\r";
const PARTICLES: &str = "get_properties 91 10 91 11 91 12 91 15";
const IMAGE: &str = "result 91 4 0 \"43776,0012abcd\"\r";

#[test]
fn sensor_availability_includes_zero_and_drops_expired_measurements() {
    let zero = Reading::new(Kind::H42, 0);
    for model in OLED {
        let mut host = Radio::new(model);
        assert_eq!(host.request(PARTICLES), EMPTY);
        host.app.particle_batch(host.now, &encode(zero));
        host.snap = host.app.control(host.now, 0, Default::default()).snapshot;
        assert_eq!(host.request(PARTICLES), ZERO, "{model:?}");
        assert_eq!(host.get(14), "0 \"H42\"");
        host.snap.particles = host.snap.particles.stale();
        assert_eq!(host.request(PARTICLES), EMPTY);
        assert_eq!(host.get(14), "0 \"H42\"");
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = Peer::new(board);
        host.particle = None;
        assert_eq!(host.request(PARTICLES), EMPTY);
        host.particle = Some(zero);
        assert_eq!(host.request(PARTICLES), ZERO);
        host.particle = None;
        host.advance(5_100);
        assert_eq!(host.request(PARTICLES), EMPTY);
        host.ask("get_properties 91 14", "91 14 0 \"H42\"");
    }
}

#[test]
fn a_probe_omitted_from_an_oversized_reply_does_not_open_a_session() {
    let overflow = format!("get_properties {}91 1", "91 5 ".repeat(28));
    let verify = |request: &mut dyn FnMut(&str) -> String| {
        assert_eq!(request("range_get 91 62 91 21 1"), "result 91 62 -4004\r");
        assert_eq!(request("air_get 91 50"), "result 91 50 -4004\r");
        assert_eq!(request("get_properties 91 1"), "result 91 1 0 1\r");
        assert!(request("range_get 91 62 91 21 1").starts_with("result 91 62 0 "));
    };
    for model in OLED {
        let mut host = Radio::new(model);
        let partial = host.request(&overflow);
        assert!(partial.starts_with("result 91 5 0 "));
        assert!(!partial.contains(" 91 1 0 1"));
        verify(&mut |command| host.request(command));
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = Peer::new(board);
        assert_eq!(host.request(&overflow), "error \"command error\" -5001\r");
        verify(&mut |command| host.request(command));
    }
}

fn probe(mut request: impl FnMut(&str) -> String, mask: u16) {
    assert_eq!(request("get_properties 91 4"), IMAGE);
    assert_eq!(
        request("get_properties 91 2 91 3"),
        format!("result 91 2 0 {mask} 91 3 0 0\r")
    );
    for (command, expected) in [
        ("range_get 91 62 91 21 1", "91 62 -4004"),
        ("air_get 91 50", "91 50 -4004"),
        ("get_properties 91 50", "91 50 -4004"),
        (r#"air_set 91 53 "010000000100000000""#, "91 53 -4004"),
        ("get_properties 91 1", "91 1 0 1"),
        (
            "get_properties 91 13 91 20 91 21",
            "91 13 -4004 91 20 -4004 91 21 -4004",
        ),
        (
            "set_properties 91 3 0 91 4 0 91 6 0 91 7 0",
            "91 3 -4002 91 4 -4002 91 6 -4002 91 7 -4002",
        ),
        ("set_properties 91 21 601", "91 21 -4005"),
        ("set_properties 91 21 0", "91 21 0"),
        ("get_properties 91 43 91 45", "91 43 -4004 91 45 -4004"),
        ("set_properties 91 40 0", "91 40 -4002"),
        ("get_properties 91 50 91 54", "91 50 -4004 91 54 -4004"),
        (
            r#"set_properties 91 53 "010000000100000000""#,
            "91 53 -4004",
        ),
        (r#"air_set 91 50 "00""#, "91 50 -4002"),
        ("air_get 91 51", "91 51 -4004"),
        ("air_get 91 54", "91 54 -4004"),
        ("range_get 91 62 91 11 2", "91 62 -4005"),
    ] {
        assert_eq!(
            request(command),
            format!("result {expected}\r"),
            "{command}"
        );
    }
}

/// Replay the shared companion vectors with each panel's documented limits.
fn air(mut request: impl FnMut(&str) -> String, slots: usize, source_pages: bool) {
    const TRACE: &str =
        include_str!("../../../../../docs/protocols/service-91/external-air-v1.tsv");
    let discovery = format!("result 91 50 0 \"01{slots:02x}18303c3f01\"\r");
    assert_eq!(request("air_get 91 50"), discovery);
    for line in TRACE.lines() {
        let (command, expected) = line.split_once('\t').unwrap();
        let command = command.strip_prefix("down ").unwrap();
        let answer = match command {
            "get_properties 91 50" => discovery.clone(),
            _ if command.starts_with("air_set 91 59 ") && !source_pages => {
                "result 91 59 -4004\r".into()
            }
            _ => format!("{expected}\r"),
        };
        assert_eq!(request(command), answer, "{command}");
    }
    // The last vector closes epoch 1. Only the diagnostic page remains available.
    for id in [54, 55, 56] {
        assert_eq!(
            request(&format!("air_get 91 {id}")),
            format!("result 91 {id} -4004\r")
        );
    }
    assert!(request("air_get 91 58").starts_with("result 91 58 0 \"010000000d00000000"));
    assert_eq!(
        request(r#"air_set 91 53 "020000000100000000""#),
        "result 91 53 0\r"
    );
    for id in [54, 55, 56, 58] {
        assert_eq!(
            request(&format!("get_properties 91 {id}")),
            format!("result 91 {id} -4004\r")
        );
        let value = request(&format!("air_get 91 {id}"));
        assert!(
            value.starts_with(&format!("result 91 {id} 0 \"0200000001000000")),
            "{value}"
        );
    }
}

#[test]
fn private_commands_use_negotiated_verbs_and_panel_capabilities() {
    for model in OLED {
        let mut host = Radio::with_identity(
            model,
            Identity {
                fw: FwVersion::running(),
                image: Some((43776, 0x0012_abcd)),
                uid: Some([0xa5; 12]),
                last_stop: Some(LastStop {
                    cause: 3,
                    note: Some((6, 2)),
                }),
            },
        );
        assert!(!host.app.link_mut().request_commissioning());
        probe(|command| host.request(command), 4067);
        assert!(host.app.link_mut().request_commissioning());
        assert_eq!(host.get(6), "0 \"a5a5a5a5a5a5a5a5a5a5a5a5\"");
        assert_eq!(
            host.app.link_mut().take_commissioning(),
            Some(CommissioningAnswer::Accepted)
        );
        assert_eq!(host.get(7), "0 \"3,6,2\"");
        assert_eq!(
            host.request("set_properties 91 20 \"60\""),
            "result 91 20 0\r"
        );
        for id in [40, 41, 42, 44, 46] {
            let result = host.get(id);
            assert!(result.starts_with("0 \""), "{model:?}: {id}: {result}");
        }
        air(|command| host.request(command), 8, true);
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = Peer::new(board);
        host.unit.set_running_image(43776, 0x0012_abcd);
        host.particle = None;
        probe(|command| host.request(command), 3906);
        host.ask("get_properties 91 6 91 7", "91 6 -4004 91 7 0 \"0,-,-\"");
        host.ask("set_properties 91 20 \"60\"", "91 20 -4003");
        for id in [40, 41, 42, 44, 46] {
            host.ask(
                &format!("get_properties 91 {id}"),
                &format!("91 {id} -4004"),
            );
        }
        for id in [43, 45] {
            host.ask(
                &format!("set_properties 91 {id} \"00\""),
                &format!("91 {id} -4003"),
            );
        }
        air(|command| host.request(command), 3, false);
    }
}

#[test]
fn curve_sync_needs_neither_a_probe_nor_a_source_session() {
    fn verify(mut request: impl FnMut(&str) -> String) {
        let line = request("get_properties 91 30");
        let fields = line
            .strip_prefix("result 91 30 0 \"")
            .unwrap()
            .strip_suffix("\"\r")
            .unwrap()
            .split(',')
            .collect::<Vec<_>>();
        assert_eq!(fields.len(), 16);
        assert_eq!(
            &fields[4..13],
            ["1", "0", "100", "0", "5", "0", "100", "0", "0"]
        );
        assert_eq!(request("air_get 91 56"), "result 91 56 -4004\r");
        for (command, expected) in [
            ("set_properties 91 31 \"2,100,100,0,5\"", "31 0"),
            ("set_properties 91 32 \"0,0,2,100,0\"", "32 -4005"),
            ("set_properties 91 31 \"3,101,100,0,5\"", "31 -4005"),
            ("set_properties 91 31 \"0,101,110,1,5\"", "31 0"),
            ("set_properties 91 31 \"1,202,100,0,1\"", "31 0"),
            ("set_properties 91 32 \"1,0,1,201,1\"", "32 -4006"),
            ("set_properties 91 33 \"1,0,-\"", "33 -4006"),
        ] {
            assert_eq!(request(command), format!("result 91 {expected}\r"));
        }
    }

    for model in OLED {
        let mut host = Radio::new(model);
        verify(|command| host.request(command));
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = Peer::new(board);
        verify(|command| host.request(command));
    }
}

#[test]
fn identify_cannot_cross_the_peer_deadline_on_a_new_downlink() {
    for profile in [&MB4, &MB4A, &RMB1] {
        for offset in [-1, 0, 1] {
            let mut peer = Peer::new(profile);
            let normal = peer.unit.display().unwrap();
            peer.ask("set_properties 91 21 30", "91 21 0");
            let lit = peer.unit.display().unwrap();
            assert_ne!(normal, lit);
            assert!(peer.unit.take_identify_chirp());
            let deadline = peer.now + 3_000;
            assert_eq!(peer.finish_poll_at(deadline, "none", offset), None);
            peer.advance(2);
            assert_eq!(
                peer.unit.display().unwrap(),
                if offset < 0 { lit } else { normal },
                "T{offset:+}"
            );
            assert!(!peer.unit.take_identify_chirp());
        }
    }
}

#[test]
fn a_new_identify_uses_the_receiving_clock_for_its_first_blink() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(profile);
        peer.ask("set_properties 91 21 30", "91 21 0");
        assert!(peer.unit.take_identify_chirp());
        let lit = peer.unit.display().unwrap();
        let reply = peer.finish_poll_at(peer.now + 3000, "set_properties 91 21 2", 0);
        assert_eq!(reply.as_deref(), Some("result 91 21 0\r"));
        assert!(peer.unit.take_identify_chirp());
        peer.advance(499);
        assert_eq!(peer.unit.display().unwrap(), lit);
        peer.advance(1);
        assert_ne!(peer.unit.display().unwrap(), lit);
    }
}

#[test]
fn particle_properties_and_domains_expire_on_the_closing_cr() {
    let mut words = [0; 13];
    words[..4].copy_from_slice(&[0, 20, 80, 8]);
    for profile in [&MB4, &MB4A, &RMB1] {
        for offset in [-1, 0, 1] {
            for (reading, command, fresh, stale) in [
                (
                    Reading::new(Kind::H42, 0),
                    "get_properties 91 2 91 10 91 11 91 12 91 14",
                    "91 2 0 3918 91 10 0 0 91 11 0 0 91 12 0 0 91 14 0 \"H42\"",
                    "91 2 0 3906 91 10 -4004 91 11 -4004 91 12 -4004 91 14 0 \"H42\"",
                ),
                (
                    Reading::new(Kind::H43, 21),
                    "get_properties 3 4",
                    "3 4 0 21",
                    "3 4 -4004",
                ),
                (
                    Reading::from_words(Kind::H44, words),
                    "get_properties 91 15",
                    "91 15 0 8",
                    "91 15 -4004",
                ),
                (
                    Reading::new(Kind::H42, 0),
                    "range_get 91 62 91 11 0",
                    "91 62 0 \"1,91,11,0,0,65535,1,0\"",
                    "91 62 -4004",
                ),
            ] {
                let mut peer = Peer::new(profile);
                peer.particle = Some(reading);
                peer.local();
                peer.particle = None;
                peer.advance(2300);
                peer.ask("get_properties 91 1", "91 1 0 1");
                let expected = if offset < 0 { fresh } else { stale };
                assert_eq!(
                    peer.finish_poll_at(5_000, command, offset).unwrap(),
                    format!("result {expected}\r"),
                    "{command} T{offset:+}"
                );
            }
        }
    }
}

#[test]
fn particle_fault_uses_the_current_downlink_clock() {
    for profile in [&MB4, &MB4A, &RMB1] {
        for offset in [-1, 0, 1] {
            let mut peer = Peer::new(profile);
            peer.local();
            peer.particle = None;
            let response = peer
                .finish_poll_at(5_000, "get_properties 91 3", offset)
                .unwrap();
            let mask = response
                .trim_end()
                .strip_prefix("result 91 3 0 ")
                .unwrap()
                .parse::<u16>()
                .unwrap();
            assert_eq!(mask & 4 != 0, offset >= 0);
        }
    }
}

#[test]
fn particle_reports_expire_before_an_empty_downlink_can_send_them() {
    for profile in [&MB4, &MB4A, &RMB1] {
        for offset in [-1, 0, 1] {
            let mut peer = Peer::new(profile);
            peer.particle = Some(Reading::new(Kind::H42, 0));
            peer.local();
            peer.particle = None;
            peer.advance(2300);
            peer.ask("get_properties 91 1", "91 1 0 1");
            let report = peer
                .finish_poll_at(5_000, "none", offset)
                .unwrap_or_default();
            assert_eq!(
                report.contains(" 91 10 0"),
                offset < 0,
                "T{offset:+} {report}"
            );
            assert_eq!(
                report.contains(" 91 11 0"),
                offset < 0,
                "T{offset:+} {report}"
            );
        }
    }
}

#[test]
fn idle_report_scheduling_respects_particle_expiry_without_rx() {
    for profile in [&MB4, &MB4A] {
        for offset in [-1, 0, 1] {
            let mut peer = Peer::new(profile);
            peer.particle = Some(Reading::new(Kind::H42, 0));
            peer.local();
            peer.particle = None;
            peer.advance(4_700);
            peer.ask("get_properties 91 1", "91 1 0 1");
            peer.advance(99);
            let now = 5_000u64.checked_add_signed(offset).unwrap();
            let report = peer.inputs.service_radio(
                &mut peer.link,
                &mut peer.reports,
                None,
                now,
                &mut peer.unit,
            );
            let line = report
                .as_ref()
                .map_or("", |frame| std::str::from_utf8(frame.as_bytes()).unwrap());
            assert_eq!(line.contains(" 91 10 0"), offset < 0, "T{offset:+} {line}");
            assert_eq!(line.contains(" 91 11 0"), offset < 0, "T{offset:+} {line}");
        }
    }
}

#[test]
fn activated_carbon_readback_is_independent_of_binding_and_participation() {
    const TRACE: &str =
        include_str!("../../../../../docs/protocols/service-91/activated-carbon.tsv");
    let verify = |request: &mut dyn FnMut(&str) -> String| {
        for line in TRACE.lines() {
            let (query, expected) = line.split_once('\t').unwrap();
            let command = query.strip_prefix("down ").unwrap();
            assert_eq!(request(command), format!("{expected}\r"), "{command}");
        }
    };
    for model in OLED {
        let mut host = Radio::new(model);
        verify(&mut |command| host.request(command));
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = Peer::new(board);
        verify(&mut |command| host.request(command));
    }
}

#[test]
fn replacing_a_sensor_updates_the_mask_values_and_domains_on_the_same_peer() {
    const FAN_DOMAIN: &str = "range_get 91 62 91 12 0";
    const SEQUENCE: [(Kind, u16, &str, &str); 4] = [
        (Kind::H42, 12, "0 0", "0 \"1,91,12,0,0,65535,1,0\""),
        (Kind::H44, 4, "-4004", "-4004"),
        (Kind::H43, 0, "-4004", "-4004"),
        (Kind::H42, 12, "0 0", "0 \"1,91,12,0,0,65535,1,0\""),
    ];
    for model in OLED {
        let mut host = Radio::new(model);
        assert_eq!(host.get(1), "0 1");
        for (kind, flags, fan, domain) in SEQUENCE {
            host.app
                .particle_batch(host.now, &encode(Reading::new(kind, 0)));
            host.snap = host.app.control(host.now, 0, Default::default()).snapshot;
            assert_eq!(
                host.get(2),
                format!("0 {}", 4067 + flags),
                "{model:?} {kind:?}"
            );
            assert_eq!(host.get(12), fan);
            assert_eq!(host.request(FAN_DOMAIN), format!("result 91 62 {domain}\r"));
        }
    }
    for board in [&MB4, &MB4A, &RMB1] {
        let mut host = Peer::new(board);
        host.ask("get_properties 91 1", "91 1 0 1");
        for (kind, flags, fan, domain) in SEQUENCE {
            host.particle = Some(Reading::new(kind, 0));
            host.ask(
                "get_properties 91 2 91 12",
                &format!("91 2 0 {} 91 12 {fan}", 3906 + flags),
            );
            host.ask(FAN_DOMAIN, &format!("91 62 {domain}"));
        }
    }
}
