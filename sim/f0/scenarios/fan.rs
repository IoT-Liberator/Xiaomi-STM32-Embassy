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
