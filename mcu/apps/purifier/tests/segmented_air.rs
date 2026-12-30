//! Exercise the private companion commands over CR-terminated downlinks.
//! Use the common poll schedule so each source age is deterministic. The
//! per-board startup and report schedules have their own tests in segmented.rs.
#[path = "support/numeric_radio.rs"]
mod numeric_radio;
use drv_pms::{Kind, Reading};
use miot_session::{Properties, Value};
use numeric_radio::Peer;
use purifier_boards::{MB4, MB4A, RMB1};

impl Peer {
    fn negotiate(&mut self) {
        self.ask("get_properties 91 1", "91 1 0 1");
        self.ask("get_properties 91 2 91 60", "91 2 0 834 91 60 0 2");
        self.ask("get_properties 91 50", r#"91 50 0 "010318303c3f01""#);
    }
}

#[test]
fn property_ranges_follow_the_fresh_sensor_and_keep_get_and_set_distinct() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(profile);
        peer.particle = None;
        peer.ask("range_get 91 62 3 4 0", "91 62 -4004");
        peer.ask("range_get 91 62 3 4 2", "91 62 -4005");
        peer.negotiate();
        peer.ask("range_get 91 62 3 4 0", "91 62 -4004");
        peer.ask("range_get 91 62 3 4 1", "91 62 -4003");
        peer.ask("range_get 91 62 3 6 0", "91 62 -4003");
        peer.ask("set_properties 91 62 1", "91 62 -4003");

        for (kind, ceiling) in [(Kind::H42, 999), (Kind::H43, 65535), (Kind::H44, 65535)] {
            peer.particle = Some(Reading::new(kind, u16::MAX));
            peer.ask("get_properties 3 4", &format!("3 4 0 {ceiling}"));
            peer.ask(
                "range_get 91 62 3 4 0",
                &format!(r#"91 62 0 "1,3,4,0,0,{ceiling},1,0""#),
            );
            peer.ask(
                "range_get 91 62 91 11 0",
                if kind == Kind::H43 {
                    "91 62 -4004"
                } else {
                    r#"91 62 0 "1,91,11,0,0,65535,1,0""#
                },
            );
            peer.ask(
                "range_get 91 62 91 12 0",
                if kind == Kind::H42 {
                    r#"91 62 0 "1,91,12,0,0,65535,1,0""#
                } else {
                    "91 62 -4004"
                },
            );
            if kind != Kind::H44 {
                peer.ask("range_get 91 62 91 15 0", "91 62 -4004");
            }
        }
        peer.ask(
            "range_get 91 62 91 15 0",
            r#"91 62 0 "1,91,15,0,1,100,1,0""#,
        );

        peer.particle = None;
        peer.advance(5100);
        peer.ask("range_get 91 62 3 4 0", "91 62 -4004");
        peer.ask("get_properties 91 1", "91 1 0 1");
        peer.ask("range_get 91 62 3 4 0", "91 62 -4004");
        peer.ask("range_get 91 62 91 11 0", "91 62 -4004");
        peer.ask("get_properties 2 1", "2 1 0 false");
    }
}

#[test]
fn property_ranges_describe_the_board_settings_and_climate() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(profile);
        peer.negotiate();
        if profile.climate.is_some() {
            peer.ask("range_get 91 62 3 7 0", "91 62 -4004");
            peer.unit.environment(Some((-15, 47)));
            peer.ask("range_get 91 62 3 7 0", r#"91 62 0 "1,3,7,0,-45,129,1,0""#);
            peer.ask("range_get 91 62 3 1 0", r#"91 62 0 "1,3,1,0,0,100,1,0""#);
            peer.ask("range_get 91 62 3 7 1", "91 62 -4003");
            peer.ask("range_get 91 62 9 11 1", r#"91 62 0 "1,9,11,1,0,14,1,0""#);
            peer.ask("range_get 91 62 13 2 0", r#"91 62 0 "1,13,2,0,0,2,1,0""#);
            peer.ask(
                "range_get 91 62 11 4 1",
                r#"91 62 0 "1,11,4,1,0,65535,1,0""#,
            );
            peer.ask("range_get 91 62 9 3 1", "91 62 -4003");
        } else {
            peer.ask("range_get 91 62 3 7 0", "91 62 -4003");
            peer.ask("range_get 91 62 9 3 1", r#"91 62 0 "1,9,3,1,300,2200,1,0""#);
            peer.ask("range_get 91 62 7 2 0", r#"91 62 0 "1,7,2,0,0,8,1,0""#);
            peer.ask(
                "range_get 91 62 9 4 1",
                r#"91 62 0 "1,9,4,1,0,2147483647,1,0""#,
            );
            peer.ask("range_get 91 62 9 11 1", "91 62 -4003");
        }
        peer.ask("range_get 91 62 91 21 0", "91 62 -4003");
        peer.ask(
            "range_get 91 62 91 21 1",
            r#"91 62 0 "1,91,21,1,0,600,1,0""#,
        );
    }
}

const OPEN: &str = r#"air_set 91 53 "010000000100000000""#;
const REGISTER: &str = r#"air_set 91 51 "0100000002000000020005342050726f""#;
// Producer 2, sequence 1, 2000 ms remaining, PM2.5 = 20 and PM10 = 80.
const SAMPLE: &str = r#"air_set 91 52 "01000000030000000200010000000000d007000005000014005000""#;
const ENABLE: &str = r#"air_set 91 57 "010000000400000001""#;
const LONG_SAMPLE: &str = r#"air_set 91 52 "01000000030000000200010000000000307500000100009600""#;
const REMOTE: &str = r#"91 55 0 "01000000040000000001020096000000""#;

impl Peer {
    fn start_remote_auto(&mut self) {
        self.negotiate();
        self.ask("set_properties 2 1 true", "2 1 0");
        self.ask(OPEN, "91 53 0");
        self.ask(REGISTER, "91 51 0");
        self.ask(LONG_SAMPLE, "91 52 0");
        self.ask(ENABLE, "91 57 0");
        self.ask("air_get 91 55", REMOTE);
    }

    // The polled firmware services UART before drive_hz advances the
    // telemetry clock. The command starts on a live poll. Only its final
    // CR straddles the peer deadline, well within the reply timeout.
    fn finish_at_deadline(&mut self, command: &str, offset_ms: i32) -> String {
        let deadline = self.now + miio_device::PEER_LOST_MS;
        self.advance(miio_device::PEER_LOST_MS - 2);
        assert_eq!(self.link.poll(self.now).unwrap().as_bytes(), b"get_down\r");
        for byte in format!("down {command}").bytes() {
            assert!(
                self.inputs
                    .receive_radio(
                        &mut self.link,
                        &mut self.reports,
                        byte,
                        self.now,
                        &mut self.unit
                    )
                    .is_none()
            );
        }
        if offset_ms >= 0 {
            self.advance(1); // Last control pass at T−1.
        }
        self.now = deadline.checked_add_signed(i64::from(offset_ms)).unwrap();
        let reply = self.line("").unwrap();
        self.inputs.drive_hz(&mut self.unit, self.now, false);
        self.line("ok");
        std::str::from_utf8(reply.as_bytes()).unwrap().to_owned()
    }
}

#[test]
fn reprobe_expires_the_old_session_before_rearming_on_the_receive_clock() {
    for board in [&MB4, &MB4A, &RMB1] {
        for offset in [-1, 0, 1] {
            let mut peer = Peer::new(board);
            peer.start_remote_auto();
            assert_eq!(
                peer.finish_at_deadline("get_properties 91 1", offset),
                "result 91 1 0 1\r"
            );
            let flags = if offset < 0 { "0101" } else { "0000" };
            assert_eq!(
                peer.request("air_get 91 58"),
                format!("result 91 58 0 \"0100000004000000{flags}00000000000000000000\"\r"),
                "{} T{offset:+}",
                board.protocol.radio_id
            );
            if offset < 0 {
                peer.ask("air_get 91 55", REMOTE);
            } else {
                peer.ask("air_get 91 55", "91 55 -4004");
                peer.ask(OPEN, "91 53 -4006");
                peer.ask(r#"air_set 91 53 "020000000100000000""#, "91 53 0");
                peer.ask(
                    "air_get 91 55",
                    r#"91 55 0 "0200000001000000000100000c000000""#,
                );
            }
        }
    }
}

#[test]
fn a_private_get_cannot_use_the_previous_control_tick_or_rearm_an_expired_peer() {
    for board in [&MB4, &MB4A, &RMB1] {
        for offset in [-1, 0, 1] {
            let mut peer = Peer::new(board);
            peer.start_remote_auto();
            let expected = if offset < 0 { REMOTE } else { "91 55 -4004" };
            assert_eq!(
                peer.finish_at_deadline("air_get 91 55", offset),
                format!("result {expected}\r"),
                "{} T{offset:+}",
                board.protocol.radio_id
            );
            peer.ask("get_properties 3 4", "3 4 0 12");
            peer.ask("air_get 91 55", expected);
        }
    }
}

#[test]
fn expired_requests_cannot_read_the_domain_or_update_the_old_session() {
    for board in [&MB4, &MB4A, &RMB1] {
        for (command, piid) in [
            ("get_properties 91 50", 50),
            ("range_get 91 62 91 21 1", 62),
            (r#"air_set 91 57 "010000000500000000""#, 57),
        ] {
            let mut peer = Peer::new(board);
            peer.start_remote_auto();
            assert_eq!(
                peer.finish_at_deadline(command, 0),
                format!("result 91 {piid} -4004\r")
            );
            peer.ask("air_get 91 58", "91 58 -4004");
        }
    }
}

#[test]
fn a_completed_probe_grants_the_full_peer_interval_from_the_terminator() {
    for board in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(board);
        peer.start_remote_auto();
        assert_eq!(
            peer.finish_at_deadline("get_properties 91 1", -1),
            "result 91 1 0 1\r"
        );
        assert_eq!(
            peer.finish_at_deadline("air_get 91 55", -1),
            format!("result {REMOTE}\r")
        );
        peer.ask("air_get 91 55", REMOTE);
    }
}

#[test]
fn private_transactions_never_use_public_setters_or_control_the_segment_display() {
    for board in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(board);
        peer.ask(OPEN, "91 53 -4004");
        peer.negotiate();
        peer.ask(
            r#"set_properties 91 53 "010000000100000000""#,
            "91 53 -4004",
        );
        peer.ask(REGISTER, "91 51 -4004");
        peer.ask(OPEN, "91 53 0");
        peer.ask(REGISTER, "91 51 0");
        peer.ask(
            r#"air_set 91 51 "0100000003000000010031414c505354554741""#,
            "91 51 0",
        );
        peer.ask(r#"air_set 91 51 "010000000400000003000141""#, "91 51 0");
        peer.ask(r#"air_set 91 51 "010000000500000004000142""#, "91 51 -4004");
        peer.ask(r#"air_set 91 53 "0100000006000000030400""#, "91 53 -4005");
        peer.ask(r#"air_set 91 52 "xyz""#, "91 52 -4005");
        peer.ask(
            &format!("air_set 91 52 \"{}\"", "00".repeat(49)),
            "91 52 -4005",
        );
        peer.ask(r#"air_set 91 52 "00" 2 1 true"#, "91 52 -4005");
        peer.ask(&SAMPLE.replacen("0100000003", "0100000007", 1), "91 52 0");
        peer.ask(&ENABLE.replacen("0100000004", "0100000008", 1), "91 57 0");
        peer.ask(r#"air_set 91 59 "010000000900000001""#, "91 59 -4004");
        peer.ask("get_properties 91 55", "91 55 -4004");
        assert!(!peer.unit.settings().power);
        assert_eq!(peer.unit.display().ram, [0; 14]);
    }
}

#[test]
fn same_sensor_coarse_expires_on_the_original_clock_even_after_a_duplicate() {
    for board in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(board);
        peer.negotiate();
        peer.ask(OPEN, "91 53 0");
        peer.ask(REGISTER, "91 51 0");
        peer.ask(SAMPLE, "91 52 0");
        let at = peer.now;
        peer.ask(SAMPLE, "91 52 0");
        peer.ask(ENABLE, "91 57 0");
        peer.ask(
            "air_get 91 55",
            r#"91 55 0 "01000000040000000001020014000000""#,
        );
        peer.ask("get_properties 3 4 91 15", "3 4 0 12 91 15 -4004");
        peer.ask(r#"air_set 91 53 "0100000005000000030106""#, "91 53 0");
        peer.ask(
            "air_get 91 55",
            r#"91 55 0 "01000000050000000601020027000000""#,
        );
        peer.advance(at + 1800 - peer.now);
        peer.ask(
            "air_get 91 55",
            r#"91 55 0 "01000000050000000600000000000000""#,
        );
        assert_eq!(peer.now, at + 2000);
    }
}

#[test]
fn auto_consumes_the_external_request_and_retires_it_on_peer_loss() {
    for board in [&MB4, &MB4A, &RMB1] {
        let mut peer = Peer::new(board);
        peer.negotiate();
        peer.ask("set_properties 2 1 true", "2 1 0");
        peer.ask(OPEN, "91 53 0");
        peer.ask(REGISTER, "91 51 0");
        // 30 seconds remaining. Disconnect well before that.
        peer.ask(LONG_SAMPLE, "91 52 0");
        let before = peer.unit.display();
        let hz = peer.advance(100);
        peer.ask(ENABLE, "91 57 0");
        let after = peer.advance(1500);
        assert!(after > hz, "{hz} -> {after}");
        assert_eq!(peer.unit.display(), before);
        assert_eq!(peer.unit.read_numeric(3, 4), Ok(Value::Int(12)));
        peer.ask("air_get 91 55", REMOTE);
        peer.advance(3000);
        peer.ask("air_get 91 55", "91 55 -4004");
        peer.negotiate();
        peer.ask(OPEN, "91 53 -4006");
        peer.ask(r#"air_set 91 53 "020000000100000000""#, "91 53 0");
        peer.ask(
            "air_get 91 55",
            r#"91 55 0 "0200000001000000000100000c000000""#,
        );
        peer.unit.contact(true);
        assert_eq!(peer.advance(100), 0);
    }
}

#[test]
fn a_uart_gap_cannot_expose_an_apparently_valid_power_command() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let line = b"down set_properties 2 1 true";
        for gap in 0..=line.len() {
            let mut peer = Peer::new(profile);
            peer.advance(200);
            assert_eq!(peer.link.poll(peer.now).unwrap().as_bytes(), b"get_down\r");
            for &byte in &line[..gap] {
                assert!(
                    peer.inputs
                        .receive_radio(
                            &mut peer.link,
                            &mut peer.reports,
                            byte,
                            peer.now,
                            &mut peer.unit
                        )
                        .is_none()
                );
            }
            peer.link.receive_error();
            assert!(
                peer.line(std::str::from_utf8(&line[gap..]).unwrap())
                    .is_none()
            );
            assert!(!peer.unit.settings().power);
            // The bad line had no reply. A complete line inside the same
            // pending downlink can be accepted again after the delimiter.
            assert_eq!(
                peer.line("down get_properties 2 1").unwrap().as_bytes(),
                b"result 2 1 0 false\r"
            );
        }
    }
}

fn read_local(peer: &mut Peer) -> (u8, u8, i32) {
    peer.advance(200);
    assert_eq!(peer.link.poll(peer.now).unwrap().as_bytes(), b"get_down\r");
    let frame = peer.line("down air_get 91 54").unwrap();
    let reply = std::str::from_utf8(frame.as_bytes()).unwrap();
    let hex = reply
        .strip_prefix("result 91 54 0 \"")
        .unwrap()
        .strip_suffix("\"\r")
        .unwrap();
    let byte = |i: usize| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
    assert_eq!(byte(8), 0);
    peer.line("ok");
    (
        byte(12),
        byte(13),
        i32::from_le_bytes([byte(16), byte(17), byte(18), byte(19)]),
    )
}

#[test]
fn climate_loss_clears_the_detail_page_even_after_a_recent_get() {
    for channel in [4, 5] {
        let mut peer = Peer::new(&RMB1);
        peer.negotiate();
        peer.ask(OPEN, "91 53 0");
        peer.ask(
            &format!(r#"air_set 91 53 "01000000020000000300{channel:02x}""#),
            "91 53 0",
        );
        peer.unit.environment(Some((21, 41)));
        let (mask, state, value) = read_local(&mut peer);
        assert_eq!(
            (mask & 0x30, state, value),
            (0x30, 1, if channel == 4 { 210 } else { 410 })
        );
        peer.unit.environment(None);
        let (mask, state, value) = read_local(&mut peer);
        assert_eq!((mask & 0x30, state, value), (0, 0, 0));
    }
}
