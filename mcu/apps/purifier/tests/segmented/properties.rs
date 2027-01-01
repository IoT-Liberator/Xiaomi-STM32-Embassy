//! Accepted commands, installed identity, particle fields and fault bits.
use super::*;

#[test]
fn only_polled_commands_are_accepted_and_updates_remain_unavailable() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let mut inputs = Polling::new(false);
        let mut link = Link::new(unit.identity());
        assert!(receive(&mut link, &mut unit, 0, b"down set_properties 2 1 true\r").is_none());
        assert_eq!(unit.demand_rpm(0, &mut inputs, true), None);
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
        assert_eq!(unit.demand_rpm(now + 2, &mut inputs, true), None);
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
        let mut inputs = Polling::new(false);
        unit.sample_feedback(0, 0);
        unit.write_numeric(service, 4, Int(123)).unwrap();
        unit.sample_feedback(interval * 1000, 0);
        assert_eq!(
            unit.read_numeric(service, 4),
            Ok(Int(123 - interval as i32))
        );
        unit.sample_feedback(130_000, 0);
        assert_eq!(unit.read_numeric(service, 4), Ok(Int(0)));
        assert_eq!(unit.demand_rpm(130_000, &mut inputs, true), None);
    }
}

#[test]
fn the_particle_extension_tracks_the_installed_sensor_and_expires_with_the_link() {
    use drv_pms::{Kind, Reading, encode};
    use miot_session::{code, numeric};
    for board in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(board);
        let mut inputs = Polling::new(false);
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
        assert_eq!(notified, [(91, 3), (91, 30), (91, 10), (91, 11)]);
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
        assert_eq!(unit.read_numeric(91, 2), Ok(Int(3906)));
    }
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
            b"result 91 2 0 3906 91 3 0 0 91 4 -4004 91 13 -4004 91 40 -4004 91 50 -4004\r"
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

#[test]
fn identify_has_one_chirp_and_blinks_without_changing_user_settings() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        unit.write_numeric(6, 1, Bool(false)).unwrap();
        let settings = unit.settings();
        let dark = unit.display().unwrap();
        unit.sample_feedback(137, 0);
        unit.write_numeric(91, 21, Int(2)).unwrap();
        assert!(unit.take_identify_chirp());
        assert!(!unit.take_identify_chirp());
        let bright = unit.display().unwrap();
        assert!(bright.on && bright.ram != dark.ram);
        for (now, frame) in [(636, bright), (637, dark), (1137, bright), (2137, dark)] {
            unit.sample_feedback(now, 0);
            assert_eq!(unit.display().unwrap(), frame);
        }
        assert_eq!(unit.settings(), settings);
        assert!(unit.write_numeric(91, 21, Int(601)).is_err());
        assert!(unit.write_numeric(91, 21, Int(-1)).is_err());
        unit.write_numeric(91, 21, Int(600)).unwrap();
        assert_eq!(unit.display().unwrap(), bright);
        unit.write_numeric(91, 21, Int(0)).unwrap();
        assert_eq!(unit.display().unwrap(), dark);
        unit.write_numeric(91, 21, Int(6)).unwrap();
        unit.sample_feedback(6137, 0);
        assert_eq!(unit.display().unwrap(), dark);
    }
}
