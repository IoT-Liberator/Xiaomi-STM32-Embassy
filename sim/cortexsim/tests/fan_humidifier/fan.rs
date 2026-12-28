//! Settings exchanges shared by the five reference fan revisions.

use super::{request, LEGACY, OK, ZA3, ZA4, ZA4_V13, ZA5, ZA5_V18};

#[test]
fn legacy_panel_settings_are_available_before_the_first_power_on() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down get_prop \"fan_level\",\"speed_level\",\"buzzer\",\"led_b\",\"angle\"\r",
            b"result 0,1,2,0,120\r",
        );
        request(&mut m, b"down set_buzzer 1\r", OK);
        request(&mut m, b"down set_led_b 2\r", OK);
        request(&mut m, b"down set_child_lock \"on\"\r", OK);
        request(
            &mut m,
            b"down set_buzzer 3\r",
            b"error \"invalid arg\" -5001\r",
        );
        request(
            &mut m,
            b"down get_prop \"power\",\"child_lock\",\"buzzer\",\"led_b\"\r",
            b"result \"off\",\"on\",1,2\r",
        );
        request(&mut m, LEGACY.turn_on, OK);
        request(
            &mut m,
            b"down get_prop \"fan_level\",\"speed_level\"\r",
            b"result 1,1\r",
        );
    }
}

#[test]
fn legacy_natural_mode_and_power_cycle_share_one_speed() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        let levels = b"down get_prop \"mode\",\"fan_level\",\"speed_level\",\"natural_level\"\r";
        request(&mut m, b"down set_fan_level 2\r", OK);
        request(&mut m, levels, b"result \"normal\",2,35,0\r");
        request(&mut m, b"down set_natural_level 61\r", OK);
        request(&mut m, levels, b"result \"natural\",3,61,61\r");
        request(&mut m, b"down set_fan_level 4\r", OK);
        request(&mut m, levels, b"result \"natural\",4,100,100\r");
        request(&mut m, b"down set_natural_level 0\r", OK);
        request(&mut m, b"down set_power \"off\"\r", OK);
        request(&mut m, levels, b"result \"normal\",4,100,0\r");
    }
}

#[test]
fn za5_off_state_blocks_swing_mode_and_delay_but_accepts_speed() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down get_properties 2 2 2 5 2 7 3 1 4 3 5 1 6 8\r",
            b"result 2 2 0 1 2 5 0 120 2 7 0 1 3 1 0 false 4 3 0 100 5 1 0 true 6 8 0 1\r",
        );
        for (property, value) in [(3, "true"), (5, "60"), (7, "0"), (10, "30")] {
            let set = format!("down set_properties 2 {property} {value}\r");
            let reply = format!("result 2 {property} -4004\r");
            request(&mut m, set.as_bytes(), reply.as_bytes());
        }
        request(&mut m, b"down set_properties 4 3 22\r", b"result 4 3 0\r");
        request(
            &mut m,
            b"down get_properties 2 1 2 3 2 5 2 7 2 10 4 3\r",
            b"result 2 1 0 false 2 3 0 false 2 5 0 120 2 7 0 1 2 10 0 0 4 3 0 22\r",
        );
        request(&mut m, b"down set_properties 6 8 50\r", b"result 6 8 0\r");
        request(&mut m, b"down set_properties 2 7 0\r", b"result 2 7 0\r");
        request(&mut m, b"down set_properties 2 2 3\r", b"result 2 2 0\r");
        request(
            &mut m,
            b"down get_properties 2 1 2 2 2 7 6 8\r",
            b"result 2 1 0 true 2 2 0 3 2 7 0 0 6 8 0 74\r",
        );
    }
}

#[test]
fn the_gear_changes_at_the_same_percentages_in_both_dialects() {
    let boundaries = [(27, 1), (28, 2), (54, 2), (55, 3), (80, 3), (81, 4)];
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(&mut m, LEGACY.turn_on, OK);
        for (percent, gear) in boundaries {
            let set = format!("down set_speed_level {percent}\r");
            let reply = format!("result {gear},{percent}\r");
            request(&mut m, set.as_bytes(), OK);
            request(
                &mut m,
                b"down get_prop \"fan_level\",\"speed_level\"\r",
                reply.as_bytes(),
            );
        }
    }
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        for (percent, gear) in boundaries {
            let set = format!("down set_properties 6 8 {percent}\r");
            let reply = format!("result 2 2 0 {gear} 6 8 0 {percent}\r");
            request(&mut m, set.as_bytes(), b"result 6 8 0\r");
            request(&mut m, b"down get_properties 2 2 6 8\r", reply.as_bytes());
        }
    }
}

#[test]
fn legacy_stall_cancels_the_timer_and_rejects_repeated_speed_changes() {
    for board in [ZA3, ZA4_V13, ZA4] {
        let mut m = board.boot();
        request(&mut m, LEGACY.turn_on, OK);
        request(&mut m, b"down set_speed_level 55\r", OK);
        request(&mut m, b"down set_poweroff_time 30\r", OK);
        // Only a positive diagnosis trips the request. Time alone cannot
        // supply a motor observation in the simulation.
        m.exchange(b"ok\r", b"");
        m.advance(12_000, super::POLL);
        m.exchange(LEGACY.read, LEGACY.on);
        m.write_input(0x24, 2);
        m.exchange(b"", b"");
        for level in [1, 27, 28, 54, 55, 80, 81, 100] {
            let set = format!("down set_speed_level {level}\r");
            request(&mut m, set.as_bytes(), b"error \"device_poweroff\" -6011\r");
            request(
                &mut m,
                b"down get_prop \"power\",\"speed_level\",\"poweroff_time\"\r",
                b"result \"off\",55,0\r",
            );
        }
        m.write_input(0x24, 0);
        request(&mut m, LEGACY.read, LEGACY.off);
        request(&mut m, LEGACY.turn_on, OK);
        request(&mut m, LEGACY.read, LEGACY.on);
    }
}

#[test]
fn za5_off_at_the_end_of_a_batch_is_never_lost() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down set_properties 2 1 true 2 1 false\r",
            b"result 2 1 0 2 1 0\r",
        );
        request(&mut m, board.dialect.read, board.dialect.off);
        request(&mut m, board.dialect.turn_on, board.dialect.accepted);
        request(
            &mut m,
            b"down set_properties 4 3 42 6 8 74 2 1 false\r",
            b"result 4 3 0 6 8 0 2 1 0\r",
        );
        request(
            &mut m,
            b"down get_properties 4 3 6 8 2 1\r",
            b"result 4 3 0 42 6 8 0 74 2 1 0 false\r",
        );
    }
}

#[test]
fn za5_repeated_addresses_keep_order_and_report_each_rejection() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        request(
            &mut m,
            b"down set_properties 2 2 0 2 2 3 2 2 5 6 8 101\r",
            b"result 2 2 -4003 2 2 0 2 2 -4003 6 8 -4003\r",
        );
        request(
            &mut m,
            b"down get_properties 2 2 6 8 2 2 2 1\r",
            b"result 2 2 0 3 6 8 0 74 2 2 0 3 2 1 0 true\r",
        );
        request(
            &mut m,
            b"down set_properties 2 2 3 2 2 4 2 1 false\r",
            b"result 2 2 0 2 2 0 2 1 0\r",
        );
        request(
            &mut m,
            b"down get_properties 2 1 2 2 6 8\r",
            b"result 2 1 0 false 2 2 0 4 6 8 0 100\r",
        );
    }
}

#[test]
fn za5_resubmitting_the_same_delay_starts_a_full_interval() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        let set = b"down set_properties 2 10 5\r";
        let accepted = b"result 2 10 0\r";
        request(&mut m, b"down set_properties 2 1 true\r", b"result 2 1 0\r");
        request(&mut m, set, accepted);
        m.exchange(b"ok\r", b"");
        m.advance(500, super::POLL);
        m.exchange(set, accepted);
        for (elapsed, remaining, on) in [
            (800, 5, true),
            (900, 4, true),
            (2_999, 1, true),
            (301, 0, false),
        ] {
            m.exchange(b"ok\r", b"");
            m.advance(elapsed, super::POLL);
            let line = format!("result 2 10 0 {remaining} 2 1 0 {on}\r");
            m.exchange(b"down get_properties 2 10 2 1\r", line.as_bytes());
        }
    }
}

#[test]
fn za5_countdown_uses_elapsed_time_across_readback_phases() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        request(&mut m, board.dialect.turn_on, board.dialect.accepted);
        request(&mut m, b"down set_properties 2 10 5\r", b"result 2 10 0\r");
        for (elapsed, remaining, power) in [
            (564, 5, true),
            (500, 4, true),
            (3_935, 1, true),
            (200, 0, false),
        ] {
            m.exchange(b"ok\r", b"");
            m.advance(elapsed, super::POLL);
            let line = format!("result 2 10 0 {remaining} 2 1 0 {power}\r");
            m.exchange(b"down get_properties 2 10 2 1\r", line.as_bytes());
        }
    }
}

#[test]
fn za5_mixed_batch_keeps_valid_edits_and_honors_the_final_stop() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        request(&mut m, board.dialect.turn_on, board.dialect.accepted);
        request(
            &mut m,
            b"down set_properties 2 2 0 6 8 41 2 2 5 2 5 77 6 8 101 4 3 19 2 1 false\r",
            b"result 2 2 -4003 6 8 0 2 2 -4003 2 5 0 6 8 -4003 4 3 0 2 1 0\r",
        );
        let get = b"down get_properties 2 1 2 2 6 8 2 3 2 5 4 3\r";
        let expected = b"result 2 1 0 false 2 2 0 2 6 8 0 41 2 3 0 true 2 5 0 77 4 3 0 19\r";
        request(&mut m, get, expected);
        m.reset();
        board.startup(&mut m);
        request(&mut m, get, expected);
    }
}

#[test]
fn za5_can_replace_and_cancel_a_timer_across_clock_wrap() {
    for board in [ZA5_V18, ZA5] {
        let mut m = board.boot();
        m.exchange(b"ok\r", b"");
        m.advance(u32::MAX - 1_000, super::POLL);
        m.exchange(board.dialect.turn_on, board.dialect.accepted);
        request(&mut m, b"down set_properties 2 10 3\r", b"result 2 10 0\r");

        // Replace the timer after wrap, then cancel past the original deadline.
        m.exchange(b"ok\r", b"");
        m.advance(950, super::POLL);
        m.exchange(b"down set_properties 2 10 5\r", b"result 2 10 0\r");
        m.exchange(b"ok\r", b"");
        m.advance(2_300, super::POLL);
        m.exchange(b"down set_properties 2 10 0\r", b"result 2 10 0\r");
        m.exchange(b"ok\r", b"");
        m.advance(5_000, super::POLL);
        m.exchange(
            b"down get_properties 2 10 2 1\r",
            b"result 2 10 0 0 2 1 0 true\r",
        );
    }
}
