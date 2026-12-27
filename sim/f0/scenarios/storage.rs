//! Reset between writes. Assert the wire result, independently of the journal.
use super::{request, Machine, ALL, CA4, OK, ZA3, ZA4, ZA4_V13, ZA5, ZA5_V18};

fn target(m: &mut Machine, percent: u8) {
    request(
        m,
        format!("down set_properties 2 6 {percent}\r").as_bytes(),
        b"result 2 6 0\r",
    );
}

fn verify_target(m: &mut Machine, percent: u8) {
    let reply = format!("result 2 6 0 {percent} 2 1 0 false\r");
    request(m, b"down get_properties 2 6 2 1\r", reply.as_bytes());
}

#[test]
fn ca4_retains_only_preferences_after_reset() {
    let mut m = CA4.boot();
    request(
        &mut m,
        b"down set_properties 2 1 true 2 6 55 2 8 true 4 1 true 5 2 1 6 1 true\r",
        b"result 2 1 0 2 6 0 2 8 0 4 1 0 5 2 0 6 1 0\r",
    );
    assert_eq!(m.output(0x44), 4);
    m.reset();
    CA4.startup(&mut m);
    assert_eq!(m.output(0x44), 2);
    request(
        &mut m,
        b"down get_properties 2 1 2 6 2 8 4 1 5 2 6 1\r",
        b"result 2 1 0 false 2 6 0 55 2 8 0 true 4 1 0 true 5 2 0 1 6 1 0 false\r",
    );
}

#[test]
fn legacy_retains_the_selected_percentage_and_clears_the_timer() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(&mut m, b"down set_power \"on\"\r", OK);
        request(&mut m, b"down set_natural_level 63\r", OK);
        request(&mut m, b"down set_angle 62\r", OK);
        request(&mut m, b"down set_poweroff_time 30\r", OK);
        request(&mut m, b"down set_buzzer 1\r", OK);
        m.reset();
        board.startup(&mut m);
        request(&mut m, b"down get_prop \"power\",\"mode\",\"fan_level\",\"speed_level\",\"angle\",\"buzzer\",\"poweroff_time\"\r",
            b"result \"off\",\"natural\",0,63,62,2,0\r");
    }
}

#[test]
fn za5_revisions_differ_at_lock_restore_but_neither_restarts_the_fan() {
    for (board, lock) in [(ZA5_V18, "true"), (ZA5, "false")] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down set_properties 6 8 63 2 5 62 4 3 42 3 1 true 2 10 30\r",
            b"result 6 8 0 2 5 0 4 3 0 3 1 0 2 10 0\r",
        );
        m.reset();
        board.startup(&mut m);
        let expected =
            format!("result 2 1 0 false 6 8 0 63 2 5 0 62 4 3 0 42 3 1 0 {lock} 2 10 0 0\r");
        request(
            &mut m,
            b"down get_properties 2 1 6 8 2 5 4 3 3 1 2 10\r",
            expected.as_bytes(),
        );
    }
}

#[test]
fn a_power_cut_before_each_commit_word_keeps_the_last_complete_record() {
    for fault in 2..=6 {
        let mut m = CA4.boot();
        target(&mut m, 55);
        target(&mut m, 65);
        m.write_input(0x40, fault);
        target(&mut m, 75);
        assert_eq!(m.output(0x44), 3);
        m.write_input(0x40, 0);
        m.reset();
        CA4.startup(&mut m);
        verify_target(&mut m, 65);
    }
}

#[test]
fn generation_zero_follows_255_only_when_the_record_is_usable() {
    // Independent CRC-32 fixtures, reflected polynomial 0xedb88320,
    // initial and final XOR zero. Only the humidity target varies.
    for (saved, crc, expected) in [(65, 0x80a4_0b3e, 65), (81, 0xfc1f_3a15, 55)] {
        let mut m = CA4.boot();
        for (start, words) in [
            (0x50, [0x5301_01ff, 55, 0, 0xdc82_e24c]),
            (0x60, [0x5301_0100, saved, 0, crc]),
        ] {
            for (index, word) in words.into_iter().enumerate() {
                m.write_input(start + index as u32 * 4, word);
            }
        }
        m.reset();
        CA4.startup(&mut m);
        verify_target(&mut m, expected);
        // A rejected record must not become the base for the next write.
        target(&mut m, 75);
        let at = if saved == 65 { 0x50 } else { 0x60 };
        assert_eq!(
            m.output(at),
            if saved == 65 {
                0x5301_0101
            } else {
                0x5301_0100
            }
        );
        m.reset();
        CA4.startup(&mut m);
        verify_target(&mut m, 75);
    }
}

#[test]
fn checksum_and_board_identity_protect_the_previous_slot() {
    let mut m = CA4.boot();
    target(&mut m, 55);
    target(&mut m, 65);
    m.write_input(0x64, m.output(0x64) ^ 1);
    m.reset();
    CA4.startup(&mut m);
    verify_target(&mut m, 55);
    m.write_input(0x50, m.output(0x50) ^ (1 << 8));
    m.reset();
    CA4.startup(&mut m);
    // Neither slot is usable. Revision 0017 starts at 70% with power off.
    verify_target(&mut m, 70);
}

#[test]
fn missing_storage_never_prevents_a_session_or_restores_power() {
    for board in ALL {
        let mut m = board.boot();
        m.write_input(0x40, 1);
        request(&mut m, board.dialect.turn_on, board.dialect.accepted);
        m.reset();
        board.startup(&mut m);
        assert_eq!(m.output(0x44), 1);
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn reconnect_after_an_absent_boot_never_overwrites_the_latest_slot_first() {
    for fault in [0, 3, 5, 6] {
        let mut m = CA4.boot();
        target(&mut m, 55);
        target(&mut m, 65);
        m.write_input(0x40, 1);
        m.reset();
        CA4.startup(&mut m);
        assert_eq!(m.output(0x44), 1);
        m.write_input(0x40, fault);
        target(&mut m, 75);
        m.write_input(0x40, 0);
        m.reset();
        CA4.startup(&mut m);
        verify_target(&mut m, if fault == 0 { 75 } else { 65 });
    }
}

#[test]
fn a_default_value_set_after_reconnect_is_still_an_explicit_write() {
    // Exercise both the 0017 startup target and a non-default edit.
    for chosen in [70, 50] {
        let mut m = CA4.boot();
        target(&mut m, 65);
        m.write_input(0x40, 1);
        m.reset();
        CA4.startup(&mut m);
        m.write_input(0x40, 0);
        verify_target(&mut m, 70);
        // Merely reading the live default must not change the retained record.
        assert_eq!(m.output(0x44), 1);
        target(&mut m, chosen);
        assert_eq!(m.output(0x44), 4);
        m.reset();
        CA4.startup(&mut m);
        verify_target(&mut m, chosen);
    }
}

#[test]
fn an_interrupted_first_write_is_not_a_saved_baseline() {
    let mut m = CA4.boot();
    m.write_input(0x40, 1);
    m.reset();
    CA4.startup(&mut m);
    m.write_input(0x40, 3);
    target(&mut m, 75);
    assert_eq!(m.output(0x44), 3);
    m.write_input(0x40, 0);
    target(&mut m, 75);
    assert_eq!(m.output(0x44), 4);
    m.reset();
    CA4.startup(&mut m);
    verify_target(&mut m, 75);
}

#[test]
fn a_valid_record_cannot_cross_between_legacy_boards() {
    let mut m = ZA3.boot();
    request(&mut m, b"down set_led_b 2\r", OK);
    assert_eq!(m.output(0x44), 4);
    m.write_input(0, ZA4.selector);
    m.reset();
    ZA4.startup(&mut m);
    assert_eq!(m.output(0x44), 0);
    request(&mut m, b"down get_prop \"led_b\"\r", b"result 0\r");
}

fn absent_boot(board: super::Board, m: &mut Machine) {
    m.write_input(0x40, 1);
    m.reset();
    board.startup(m);
    assert_eq!(m.output(0x44), 1);
}

fn journal(m: &Machine) -> [u32; 8] {
    std::array::from_fn(|i| m.output(0x50 + 4 * i as u32))
}

#[test]
fn reconnecting_with_a_power_request_does_not_save_unrelated_defaults() {
    fn check(board: super::Board, set: &[u8], reply: &[u8], get: &[u8], saved: &[u8]) {
        let p = board.dialect;
        let mut m = board.boot();
        request(&mut m, set, reply);
        let before = journal(&m);
        absent_boot(board, &mut m);
        m.write_input(0x40, 0);
        request(&mut m, p.turn_on, p.accepted);
        request(&mut m, get, saved);
        request(&mut m, p.read, p.on);
        assert_eq!(journal(&m), before);
        m.reset();
        board.startup(&mut m);
        request(&mut m, p.read, p.off);
        request(&mut m, get, saved);
    }

    check(
        CA4,
        b"down set_properties 2 6 65\r",
        b"result 2 6 0\r",
        b"down get_properties 2 6\r",
        b"result 2 6 0 65\r",
    );
    for board in [ZA3, ZA4_V13, ZA4] {
        check(
            board,
            b"down set_fan_level 3\r",
            OK,
            b"down get_prop \"speed_level\"\r",
            b"result 74\r",
        );
    }
    for board in [ZA5_V18, ZA5] {
        check(
            board,
            b"down set_properties 6 8 68\r",
            b"result 6 8 0\r",
            b"down get_properties 6 8\r",
            b"result 6 8 0 68\r",
        );
    }
}

#[test]
fn ca4_keeps_observations_and_only_accepted_edits_during_an_outage() {
    let mut m = CA4.boot();
    request(
        &mut m,
        b"down set_properties 2 6 65 2 8 true 5 2 1\r",
        b"result 2 6 0 2 8 0 5 2 0\r",
    );
    let before = journal(&m);
    absent_boot(CA4, &mut m);
    m.sample(&[0x8093_6666, 0xa200, 0, 72, 0]);
    request(
        &mut m,
        b"down set_properties 2 1 true 2 6 50 5 2 9 6 1 true\r",
        b"result 2 1 0 2 6 0 5 2 -4002 6 1 0\r",
    );
    assert_eq!(journal(&m), before);
    m.write_input(0x40, 0);
    m.exchange(b"", b"");
    assert_eq!(m.output(0x44), 4);
    request(
        &mut m,
        b"down get_properties 2 1 2 6 2 7 2 8 5 2 6 1\r",
        b"result 2 1 0 true 2 6 0 50 2 7 0 72 2 8 0 true 5 2 0 1 6 1 0 true\r",
    );
    m.reset();
    CA4.startup(&mut m);
    request(
        &mut m,
        b"down get_properties 2 1 2 6 2 7 2 8 5 2 6 1\r",
        b"result 2 1 0 false 2 6 0 50 2 7 -4004 2 8 0 true 5 2 0 1 6 1 0 false\r",
    );
}

#[test]
fn legacy_offline_mode_change_keeps_the_saved_speed_and_live_timer() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(&mut m, board.dialect.turn_on, OK);
        request(&mut m, b"down set_natural_level 61\r", OK);
        request(&mut m, b"down set_led_b 2\r", OK);
        absent_boot(board, &mut m);
        request(&mut m, board.dialect.turn_on, OK);
        request(&mut m, b"down set_natural_level 0\r", OK);
        request(&mut m, b"down set_child_lock \"on\"\r", OK);
        request(&mut m, b"down set_poweroff_time 30\r", OK);
        m.write_input(0x40, 0);
        request(
            &mut m,
            b"down get_prop \"power\",\"mode\",\"fan_level\",\"speed_level\",\"led_b\",\"child_lock\",\"poweroff_time\"\r",
            b"result \"on\",\"normal\",3,61,2,\"on\",30\r",
        );
        m.reset();
        board.startup(&mut m);
        request(
            &mut m,
            b"down get_prop \"power\",\"mode\",\"fan_level\",\"speed_level\",\"led_b\",\"child_lock\",\"poweroff_time\"\r",
            b"result \"off\",\"normal\",0,61,2,\"off\",0\r",
        );
    }
}

#[test]
fn za5_offline_edits_keep_the_saved_mode_and_revision_specific_lock() {
    for (board, lock) in [(ZA5_V18, "true"), (ZA5, "false")] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down set_properties 6 8 62 2 7 0 3 1 true 4 3 48\r",
            b"result 6 8 0 2 7 0 3 1 0 4 3 0\r",
        );
        absent_boot(board, &mut m);
        request(
            &mut m,
            b"down set_properties 2 2 1 2 5 80 2 10 30\r",
            b"result 2 2 0 2 5 0 2 10 0\r",
        );
        m.write_input(0x40, 0);
        let get = b"down get_properties 2 1 6 8 2 7 2 3 2 5 4 3 3 1 2 10\r";
        let expected = |power, timer| {
            format!("result 2 1 0 {power} 6 8 0 1 2 7 0 0 2 3 0 true 2 5 0 80 4 3 0 48 3 1 0 {lock} 2 10 0 {timer}\r")
        };
        request(&mut m, get, expected(true, 30).as_bytes());
        m.reset();
        board.startup(&mut m);
        request(&mut m, get, expected(false, 0).as_bytes());
    }
}

#[test]
fn za5_timed_or_supervised_shutdown_clears_the_running_lock_record() {
    for board in [ZA5_V18, ZA5] {
        for stop in [0, 1, 2] {
            let mut m = board.boot();
            request(
                &mut m,
                b"down set_properties 6 8 62 3 1 true 2 10 1\r",
                b"result 6 8 0 3 1 0 2 10 0\r",
            );
            let running = journal(&m);
            if stop == 0 {
                m.exchange(b"ok\r", b"");
                m.advance(1000, super::POLL);
            } else {
                m.write_input(0x24, stop);
                m.exchange(b"", b"");
                m.write_input(0x24, 0);
            }
            assert_ne!(journal(&m), running);
            m.reset();
            board.startup(&mut m);
            request(
                &mut m,
                b"down get_properties 2 1 6 8 3 1 2 10\r",
                b"result 2 1 0 false 6 8 0 62 3 1 0 false 2 10 0 0\r",
            );
        }
    }
}

#[test]
fn legacy_reconnect_without_a_reset_keeps_the_live_buzzer_value() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(&mut m, b"down set_buzzer 1\r", OK);
        m.write_input(0x40, 1);
        request(&mut m, b"down set_led_b 2\r", OK);
        m.write_input(0x40, 0);
        let get = b"down get_prop \"buzzer\",\"led_b\"\r";
        request(&mut m, get, b"result 1,2\r");
        m.reset();
        board.startup(&mut m);
        request(&mut m, get, b"result 2,2\r");
    }
}

#[test]
fn za5_power_and_timer_alone_never_create_a_settings_record() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        let before = journal(&m);
        request(
            &mut m,
            b"down set_properties 2 1 true 2 10 5\r",
            b"result 2 1 0 2 10 0\r",
        );
        assert_eq!(journal(&m), before);
        request(
            &mut m,
            b"down set_properties 2 1 false\r",
            b"result 2 1 0\r",
        );
        assert_eq!(journal(&m), before);
    }
}

#[test]
fn legacy_absent_boot_uses_zero_angle_and_buzzer_until_blank_storage_returns() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        let get = b"down get_prop \"angle\",\"buzzer\",\"led_b\"\r";
        let empty = journal(&m);
        request(&mut m, get, b"result 120,2,0\r");
        absent_boot(board, &mut m);
        request(&mut m, get, b"result 0,0,0\r");
        request(&mut m, board.dialect.turn_on, OK);
        request(&mut m, get, b"result 0,0,0\r");
        request(&mut m, b"down set_led_b 2\r", OK);
        assert_eq!(journal(&m), empty);

        m.write_input(0x40, 0);
        request(&mut m, get, b"result 120,2,2\r");
        request(&mut m, board.dialect.read, board.dialect.on);
        m.reset();
        board.startup(&mut m);
        request(&mut m, get, b"result 120,2,2\r");
        request(&mut m, board.dialect.read, board.dialect.off);
    }
}

#[test]
fn za5_absent_boot_preferences_never_stand_in_for_missing_climate() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        let get = b"down get_properties 2 7 4 3 5 1 7 1 7 7\r";
        let defaults = b"result 2 7 0 1 4 3 0 100 5 1 0 true 7 1 -4004 7 7 -4004\r";
        let empty = journal(&m);
        request(&mut m, get, defaults);
        absent_boot(board, &mut m);
        request(
            &mut m,
            get,
            b"result 2 7 0 0 4 3 0 0 5 1 0 false 7 1 -4004 7 7 -4004\r",
        );
        m.write_input(0x40, 0);
        request(&mut m, board.dialect.turn_on, board.dialect.accepted);
        request(&mut m, get, defaults);
        request(&mut m, board.dialect.read, board.dialect.on);
        assert_eq!(journal(&m), empty);
    }
}

#[test]
fn za5_reconnect_accepts_an_explicit_zero_but_ignores_a_rejected_edit() {
    for board in [ZA5_V18, ZA5] {
        for (corrupt, expected_buzzer) in [(false, false), (true, true)] {
            let mut m = board.boot();
            request(
                &mut m,
                b"down set_properties 4 3 42 5 1 false\r",
                b"result 4 3 0 5 1 0\r",
            );
            if corrupt {
                m.write_input(0x5c, m.output(0x5c) ^ 1);
            }
            absent_boot(board, &mut m);
            let before = journal(&m);
            request(
                &mut m,
                b"down set_properties 4 3 0 2 7 0\r",
                b"result 4 3 0 2 7 -4004\r",
            );
            assert_eq!(journal(&m), before);
            m.write_input(0x40, 0);
            let get = b"down get_properties 2 7 4 3 5 1\r";
            let expected = format!("result 2 7 0 1 4 3 0 0 5 1 0 {expected_buzzer}\r");
            request(&mut m, get, expected.as_bytes());
            m.reset();
            board.startup(&mut m);
            request(&mut m, get, expected.as_bytes());
        }
    }
}

#[test]
fn unplugging_a_blank_store_preserves_the_live_lock_and_erased_defaults() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        let empty = journal(&m);
        request(&mut m, b"down set_properties 3 1 true\r", b"result 3 1 0\r");
        assert_eq!(journal(&m), empty);
        m.write_input(0x40, 1);
        request(&mut m, b"down set_properties 4 3 75\r", b"result 4 3 0\r");
        let get = b"down get_properties 2 7 4 3 5 1 3 1\r";
        let live = b"result 2 7 0 1 4 3 0 75 5 1 0 true 3 1 0 true\r";
        request(&mut m, get, live);
        m.write_input(0x40, 0);
        request(&mut m, get, live);
        m.reset();
        board.startup(&mut m);
        request(
            &mut m,
            get,
            b"result 2 7 0 1 4 3 0 75 5 1 0 true 3 1 0 false\r",
        );
    }
}

#[test]
fn ca4_trip_preserves_the_pending_off_checkpoint_during_a_storage_outage() {
    for offline in [false, true] {
        let p = CA4.dialect;
        let mut m = CA4.boot();
        request(&mut m, p.turn_on, p.accepted);
        for _ in 0..3 {
            request(&mut m, p.read, p.on);
        }
        m.write_input(0x40, u32::from(offline));
        request(&mut m, b"down set_properties 2 1 false\r", p.accepted); // t=1000ms
        request(&mut m, p.turn_on, p.accepted); // t=1200ms
        for _ in 0..4 {
            request(&mut m, p.read, p.on);
        }
        m.write_input(0x24, 1);
        m.exchange(b"", b"");
        assert_eq!(m.output(0x28), 6);
        m.write_input(0x24, 0);
        m.write_input(0x40, 0);
        m.exchange(b"", b"");
        request(&mut m, b"down get_properties 2 9\r", b"result 2 9 0 2\r");
        m.reset();
        CA4.startup(&mut m);
        request(&mut m, b"down get_properties 2 9\r", b"result 2 9 0 1\r");
    }
}
