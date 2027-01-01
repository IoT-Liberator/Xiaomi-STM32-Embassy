//! What the host writes through MIIO v17 and which actions it runs, through [`link_service::HostLink`]: the
//! effect on the controller and on the values of the EEPROM, and the result codes.

mod common;

use common::{ctl, eeprom_values, identify, new_link, pull, ready_to_poll};
use purifier_core::Mode;

#[test]
fn set_is_applied_before_the_result_line() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 2 2 true 2 4 9\r", &mut ctl);
    assert!(ctl.settings().power);
    assert_eq!(ctl.settings().fan_level, 1);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 2 2 0 2 4 -4005\r");
}

#[test]
fn an_open_door_refuses_power_on_but_accepts_power_off_in_the_same_batch() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    link.model_state.power_refused = true;
    link.on_bytes(3, b"down set_properties 2 2 true 2 2 false\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 2 2 1 2 2 0\r");
    assert!(!ctl.settings().power);
}

#[test]
fn aqi_heartbeat_write_is_accepted_in_the_published_range() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(
        3,
        b"down set_properties 13 9 60 13 9 65535 13 9 0\r",
        &mut ctl,
    );
    assert_eq!(
        pull(&mut link, &ctl, 3),
        b"result 13 9 0 13 9 -4005 13 9 0\r"
    );
}

#[test]
fn a_refused_write_says_why() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 3 6 5 9 1 3000 7 1 1\r", &mut ctl);
    assert_eq!(
        pull(&mut link, &ctl, 3),
        b"result 3 6 -4002 9 1 -4004 7 1 -4005\r"
    );
}

#[test]
fn the_display_switch_keeps_the_brightness_and_the_host_counts_it_down() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    // Settings brightness 1 (dim) is MIIO 1; 6:6 off turns the display off (settings 0).
    link.on_bytes(3, b"down set_properties 6 6 false\r", &mut ctl);
    assert_eq!(ctl.settings().brightness, 0);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 6 6 0\r");
    link.on_bytes(4, b"ok\r", &mut ctl);
    let _ = pull(&mut link, &ctl, 4);
    link.on_bytes(5, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 400), b"get_down\r");
    link.on_bytes(401, b"down set_properties 6 6 true\r", &mut ctl);
    assert_eq!(ctl.settings().brightness, 1);
    let _ = pull(&mut link, &ctl, 401);
    link.on_bytes(402, b"ok\r", &mut ctl);
    let _ = pull(&mut link, &ctl, 402);
    link.on_bytes(403, b"ok\r", &mut ctl);
    // MIIO 6:1 = 0 is the brightest: settings 2.
    assert_eq!(pull(&mut link, &ctl, 800), b"get_down\r");
    link.on_bytes(801, b"down set_properties 6 1 0\r", &mut ctl);
    assert_eq!(ctl.settings().brightness, 2);
    assert_eq!(pull(&mut link, &ctl, 801), b"result 6 1 0\r");
}

#[test]
fn v17_get_uses_one_valid_table_without_repairing_the_eeprom() {
    for (raw, good, band) in [
        (u32::MAX, 75, 2),
        (0, 75, 2),
        (35, 75, 2),
        (36, 36, 2),
        (75, 75, 2),
        (100, 100, 1),
        (114, 114, 1),
        (115, 75, 2),
        (0x1_0072, 75, 2),
    ] {
        let mut ctl = ctl();
        let mut link = new_link();
        let mut saved = eeprom_values();
        saved.aqi_good = raw;
        link.set_eeprom_values(Some(saved));
        ready_to_poll(&mut link, &mut ctl);
        link.on_bytes(3, b"down get_properties 13 4 13 6 13 8\r", &mut ctl);
        let snap = link_service::Snapshot {
            pm25: Some(100),
            ..Default::default()
        };
        let mut line = [0; link_service::LINE_OUT];
        let reply = link.poll_tx(3, ctl.settings(), snap, &mut line).unwrap();
        assert_eq!(
            std::str::from_utf8(reply).unwrap(),
            format!("result 13 4 0 \"35,{good},115,150,250\" 13 6 0 {good} 13 8 0 {band}\r"),
            "stored threshold {raw}"
        );
        assert_eq!(link.eeprom_values(), Some(&saved));
        assert!(!link.take_eeprom_values_changed());
    }
}

#[test]
fn writes_to_the_settings_memory_are_checked_and_kept() {
    let mut ctl = ctl();
    let mut link = new_link();
    link.set_eeprom_values(Some(eeprom_values()));
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(
        3,
        b"down set_properties 9 1 4000 9 1 1999 10 2 1800 10 1 1800 10 7 1200 13 6 36 13 6 115 9 2 10 15 12 1 15 11 1 15 12 1 10 10 14\r",
        &mut ctl,
    );
    assert_eq!(
        pull(&mut link, &ctl, 3),
        b"result 9 1 0 9 1 -4005 10 2 0 10 1 -4003 10 7 0 13 6 0 13 6 -4005 9 2 -4002 15 12 0 15 11 0 15 12 0 10 10 0\r"
    );
    assert!(link.take_eeprom_values_changed());
    let s = *link.eeprom_values().unwrap();
    assert_eq!(s.filter_max_h, 4000);
    assert_eq!(s.speeds, [2150, 1800, 1600, 1300, 770, 390, 2150]);
    assert_eq!(s.aqi_good, 36);
    // 15:12 before the country was 1 is accepted and ignored; after, it is taken.
    assert_eq!((s.country, s.temp_unit), (1, 1));
    // 10:7 = 1200 is favorite level 3; 10:10 = 14 then sets 2150.
    assert_eq!(ctl.settings().favorite_level, 14);
    assert_eq!(s.favorite_rpm(), 2150);
    assert_eq!(link.take_filter_use(), None);
}

#[test]
fn the_power_action_toggles_and_an_unknown_action_is_refused() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    let power = ctl.settings().power;
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down action 8 1\r", &mut ctl);
    assert_eq!(ctl.settings().power, !power);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 8 1 0\r");
    link.on_bytes(4, b"ok\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 400), b"get_down\r");
    link.on_bytes(401, b"down action 4 1\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 401), b"result 4 1 -4003\r");
}

#[test]
fn garbage_does_not_change_settings() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"\x00\xff junk\rdown none\r", &mut ctl);
    assert!(!ctl.settings().power);
    assert_eq!(ctl.settings().mode, Mode::Auto);
}

#[test]
fn a_text_for_the_app_is_stored() {
    let mut ctl = ctl();
    let mut link = new_link();
    link.set_eeprom_values(Some(eeprom_values()));
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(
        3,
        b"down set_properties 15 4 \"abcdefghijklmnopqr\"\r",
        &mut ctl,
    );
    assert_eq!(pull(&mut link, &ctl, 3), b"result 15 4 0\r");
    assert!(link.take_eeprom_values_changed());
    assert_eq!(
        &link.eeprom_values().unwrap().cola[..18],
        b"abcdefghijklmnopqr"
    );
}

#[test]
fn a_second_text_item_cannot_erase_the_app_fields() {
    let mut ctl = ctl();
    let mut link = new_link();
    link.set_eeprom_values(Some(eeprom_values()));
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(
        3,
        b"down set_properties 15 4 \"hello\" 15 4 \"second\" 2 2 true\r",
        &mut ctl,
    );
    assert_eq!(&link.eeprom_values().unwrap().cola[..5], b"hello");
    assert!(link.take_eeprom_values_changed());
    assert!(ctl.settings().power);
    assert_eq!(
        pull(&mut link, &ctl, 3),
        b"result 15 4 0 15 4 -4005 2 2 0\r"
    );
}

#[test]
fn only_the_first_text_can_change_the_two_app_fields() {
    let mut ctl = ctl();
    let mut link = new_link();
    let mut saved = eeprom_values();
    saved.cola.fill(b'X');
    link.set_eeprom_values(Some(saved));
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(
        3,
        b"down set_properties 3 6 \"unused\" 15 4 \"ignored\"\r",
        &mut ctl,
    );
    assert_eq!(link.eeprom_values().unwrap().cola, saved.cola);
    assert!(!link.take_eeprom_values_changed());
    assert_eq!(pull(&mut link, &ctl, 3), b"result 3 6 -4002 15 4 -4005\r");
}

#[test]
fn an_explicit_empty_app_text_can_still_clear_both_fields() {
    let mut ctl = ctl();
    let mut link = new_link();
    let mut saved = eeprom_values();
    saved.cola.fill(b'X');
    link.set_eeprom_values(Some(saved));
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(3, b"down set_properties 15 4 \"\"\r", &mut ctl);
    assert_eq!(link.eeprom_values().unwrap().cola, [0; 32]);
    assert!(link.take_eeprom_values_changed());
    assert_eq!(pull(&mut link, &ctl, 3), b"result 15 4 0\r");
}

#[test]
fn the_first_app_text_keeps_its_original_two_field_limit() {
    let mut ctl = ctl();
    let mut link = new_link();
    link.set_eeprom_values(Some(eeprom_values()));
    ready_to_poll(&mut link, &mut ctl);
    let line = format!(
        "down set_properties 2 2 false 15 4 \"{}\"\r",
        "a".repeat(100)
    );
    link.on_bytes(3, line.as_bytes(), &mut ctl);
    assert_eq!(link.eeprom_values().unwrap().cola, [b'a'; 32]);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 2 2 0 15 4 0\r");
}

#[test]
fn a_touch_while_locked_raises_an_event() {
    let mut ctl = ctl();
    let mut link = new_link();
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(4, b"down none\r", &mut ctl);
    link.report_locked_touch();
    let mut now = 5;
    loop {
        let line = pull(&mut link, &ctl, now);
        if line == b"event_occured 8 1\r" {
            break;
        }
        link.on_bytes(now, b"ok\r", &mut ctl);
        now += 100;
        assert!(now < 2_000, "event 8:1 not sent");
    }
}

#[test]
fn a_motor_speed_from_the_host_is_handed_over_once() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 10 8 1200 10 8 100\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 10 8 0 10 8 -4005\r");
    assert_eq!(link.take_motor_speed(), Some((1200, ctl.mode_gen())));
    assert_eq!(link.take_motor_speed(), None);
}

#[test]
fn the_host_can_read_why_the_controller_restarted() {
    let mut ctl = ctl();
    let mut link = new_link();
    link.set_reboot_cause(3);
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(3, b"down get_properties 15 6\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 15 6 0 3\r");
}

#[test]
fn a_batch_that_arrives_in_two_parts_sets_level_and_mode() {
    let mut ctl = ctl();
    let mut link = new_link();
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 2 4 1 2 5 ", &mut ctl);
    assert_eq!(ctl.settings().mode, Mode::Auto);
    link.on_bytes(4, b"3\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 4), b"result 2 4 0 2 5 0\r");
    assert_eq!(ctl.settings().mode, Mode::Manual);
    assert_eq!(ctl.settings().fan_level, 1);
}

#[test]
fn filter_hours_require_a_current_tag_behind_a_closed_door() {
    use link_service::{FilterTag, LINE_OUT, Snapshot};
    for (door_open, lost_before_reply, accepted) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let mut ctl = ctl();
        let mut link = new_link();
        link.set_eeprom_values(Some(eeprom_values()));
        identify(&mut link, &mut ctl);
        let snap = Snapshot {
            door_open,
            filter_tag: Some(FilterTag {
                uid: [1; 7],
                use_readable: true,
                pages: None,
            }),
            ..Snapshot::default()
        };
        let mut out = [0; LINE_OUT];
        assert_eq!(
            link.poll_tx(2, ctl.settings(), snap, &mut out),
            Some(&b"get_down\r"[..])
        );
        if lost_before_reply {
            link.observe_filter_tag(false, false);
        }
        link.on_bytes(3, b"down set_properties 9 2 10\r", &mut ctl);
        let result = if accepted {
            &b"result 9 2 0\r"[..]
        } else {
            &b"result 9 2 -4002\r"[..]
        };
        assert_eq!(pull(&mut link, &ctl, 3), result);
        assert_eq!(link.take_filter_use(), accepted.then_some(36_000));
    }
}

#[test]
fn an_erased_favorite_word_does_not_override_the_live_preset_for_a_custom_speed() {
    let mut ctl = ctl();
    let mut link = new_link();
    let mut initial = eeprom_values();
    initial.speeds[link_service::eeprom_values::SPEED_FAVORITE] = u32::MAX;
    link.set_eeprom_values(Some(initial));
    link.model_state.favorite_unset = true;
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(3, b"down set_properties 10 10 3 10 7 1001\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 10 10 0 10 7 0\r");
    link.on_bytes(4, b"ok\r", &mut ctl);
    let mut now = 4;
    common::deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down get_properties 10 7 10 10\r",
    );
    assert_eq!(
        pull(&mut link, &ctl, now),
        b"result 10 7 0 1001 10 10 0 3\r"
    );
}

#[test]
fn erased_3h_preferences_have_factory_reads_without_writing_or_driving_the_motor() {
    let mut ctl = ctl();
    let mut link = new_link();
    let erased = link_service::EepromValues {
        speeds: [u32::MAX; 7],
        filter_max_h: u32::MAX,
        temp_unit: -1,
        ..eeprom_values()
    };
    link.set_eeprom_values(Some(erased));
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(
        3,
        b"down get_properties 9 1 10 1 10 2 10 3 10 4 10 5 10 6 10 7 10 10 15 12\r",
        &mut ctl,
    );
    assert_eq!(
        String::from_utf8(pull(&mut link, &ctl, 3)).unwrap(),
        "result 9 1 0 3500 10 1 0 2150 10 2 0 1900 10 3 0 1600 10 4 0 1300 10 5 0 770 10 6 0 390 10 7 0 2150 10 10 0 14 15 12 0 0\r"
    );
    assert_eq!(link.eeprom_values(), Some(&erased));
    assert!(!link.take_eeprom_values_changed());
    assert_eq!(ctl.settings().favorite_level, 0);
    assert!(!ctl.settings().power);
    link.on_bytes(4, b"ok\r", &mut ctl);
    let mut now = 4;
    for (level, rpm) in [(6, 1360), (0, 390), (14, 2150)] {
        common::deliver_down(
            &mut link,
            &mut ctl,
            &mut now,
            format!("down set_properties 10 10 {level}\r").as_bytes(),
        );
        assert_eq!(pull(&mut link, &ctl, now), b"result 10 10 0\r");
        link.on_bytes(now, b"ok\r", &mut ctl);
        common::deliver_down(
            &mut link,
            &mut ctl,
            &mut now,
            b"down get_properties 10 10 10 7\r",
        );
        assert_eq!(
            pull(&mut link, &ctl, now),
            format!("result 10 10 0 {level} 10 7 0 {rpm}\r").as_bytes()
        );
        link.on_bytes(now, b"ok\r", &mut ctl);
    }
}

#[test]
fn v17_headless_keeps_app_data_and_hides_display_units() {
    use link_service::{HostLink, Identity};
    use purifier_profiles::{
        Model,
        wire::{Product, product},
    };
    const BASE: Product = *product(Model::Mb3.expect_buffered());
    static HEADLESS: Product = Product {
        wire: BASE.wire.with_display(false),
        ..BASE
    };
    let mut ctl = ctl();
    let mut link = HostLink::with_product(
        Identity {
            fw: common::fw(),
            image: None,
            uid: None,
            last_stop: None,
        },
        0,
        &HEADLESS,
    );
    let mut values = eeprom_values();
    values.country = 1;
    values.temp_unit = 0;
    values.app_extra = 9;
    link.set_eeprom_values(Some(values));
    ready_to_poll(&mut link, &mut ctl);
    link.on_bytes(3, b"down set_properties 15 1 17 15 12 1\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 15 1 0 15 12 -4003\r");
    let stored = link.eeprom_values().unwrap();
    assert_eq!((stored.app_extra, stored.temp_unit), (17, 0));
    let mut now = 3;
    common::deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down get_properties 15 1 15 12\r",
    );
    assert_eq!(
        pull(&mut link, &ctl, now),
        b"result 15 1 0 17 15 12 -4001\r"
    );
}
