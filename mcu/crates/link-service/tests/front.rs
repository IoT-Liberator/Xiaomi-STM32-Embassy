//! MIIO polling and the stock properties through [`Front`].
use link_service::{Front, FwVersion, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Mode, Settings};

fn fw() -> FwVersion {
    FwVersion {
        major: 0,
        minor: 1,
        patch: 0,
        build: 0,
    }
}

fn ctl() -> Controller {
    Controller::new(
        Settings {
            power: false,
            mode: Mode::Auto,
            fan_level: 1,
            favorite_level: 0,
            child_lock: false,
            buzzer: true,
            brightness: 1,
        },
        None,
    )
}

fn front(_unused: bool) -> Front {
    Front::new(
        Identity {
            fw: fw(),
            image: None,
            uid: None,
        },
        0,
    )
}

fn pull(front: &mut Front, ctl: &Controller, now: u64) -> Vec<u8> {
    let mut out = [0u8; LINE_OUT];
    front
        .poll_tx(now, ctl.settings(), Snapshot::default(), &mut out)
        .unwrap_or_default()
        .to_vec()
}

fn identify(front: &mut Front, ctl: &mut Controller) {
    assert_eq!(pull(front, ctl, 0), b"model zhimi.airpurifier.mb3\r");
    front.on_bytes(1, b"ok\r", ctl);
    assert_eq!(pull(front, ctl, 1), b"ble_config set 1182 0100\r");
    front.on_bytes(1, b"ok\r", ctl);
    assert_eq!(pull(front, ctl, 1), b"mcu_version 0100\r");
    front.on_bytes(2, b"ok\r", ctl);
}

#[test]
fn set_is_applied_before_the_result_line() {
    let mut ctl = ctl();
    let mut link = front(true);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 2 2 true 2 4 9\r", &mut ctl);
    assert!(ctl.settings().power);
    assert_eq!(ctl.settings().fan_level, 1);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 2 2 0 2 4 -4005\r");
}

#[test]
fn aqi_heartbeat_write_is_accepted_in_the_published_range() {
    let mut ctl = ctl();
    let mut link = front(true);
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
fn stock_codes_for_unknown_and_read_only_sets() {
    let mut ctl = ctl();
    let mut link = front(true);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 3 6 5 9 1 3000 7 1 1\r", &mut ctl);
    assert_eq!(
        pull(&mut link, &ctl, 3),
        b"result 3 6 -4002 9 1 -4004 7 1 -4005\r"
    );
}

#[test]
fn display_switch_keeps_the_brightness_and_6_1_counts_down() {
    let mut ctl = ctl();
    let mut link = front(true);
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

fn stock() -> link_service::Stock {
    link_service::Stock {
        speeds: [2150, 1900, 1600, 1300, 770, 390, 2150],
        filter_max_h: 3500,
        aqi_good: 75,
        app_extra: 0,
        country: 44,
        temp_unit: 0,
        cola: [0; 32],
        hw_version: 0,
        i2c_errors: 0,
        use_time_s: 0,
        purify_volume: 0,
        aqi_sum: 0,
        aqi_samples: 0,
    }
}

#[test]
fn eeprom_backed_sets_follow_v17() {
    let mut ctl = ctl();
    let mut link = front(true);
    link.set_stock(Some(stock()));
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
    assert!(link.take_stock_changed());
    let s = *link.stock().unwrap();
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
fn stock_actions_toggle_power_and_step_the_mode() {
    let mut ctl = ctl();
    let mut link = front(true);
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
    let mut link = front(true);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"\x00\xff junk\rdown none\r", &mut ctl);
    assert!(!ctl.settings().power);
    assert_eq!(ctl.settings().mode, Mode::Auto);
}

#[test]
fn miio_net_change_reaches_the_display() {
    let mut ctl = ctl();
    let mut link = front(false);
    assert_eq!(link.net_ui(), ui_3h::NetUi::Unknown);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down MIIO_net_change uap\r", &mut ctl);
    assert_eq!(link.net_ui(), ui_3h::NetUi::Commissioning);
    let mut now = 3;
    for (token, want) in [
        (&b"unprov"[..], ui_3h::NetUi::Unprovisioned),
        (b"offline", ui_3h::NetUi::Connecting),
        (b"local", ui_3h::NetUi::Local),
        (b"cloud", ui_3h::NetUi::Online),
        (b"updating", ui_3h::NetUi::Updating),
    ] {
        // Answer reports until the device polls again, then deliver the change.
        loop {
            now += 1_000;
            let asked = pull(&mut link, &ctl, now);
            if asked == b"get_down\r" {
                break;
            }
            if !asked.is_empty() {
                link.on_bytes(now, b"ok\r", &mut ctl);
            }
        }
        let mut line = b"down MIIO_net_change ".to_vec();
        line.extend_from_slice(token);
        line.push(b'\r');
        link.on_bytes(now, &line, &mut ctl);
        assert_eq!(link.net_ui(), want, "{}", String::from_utf8_lossy(token));
    }
    assert!(!link.extended());
}

/// Answer reports until the device polls again, then deliver one `down` line.
fn deliver_down(link: &mut Front, ctl: &mut Controller, now: &mut u64, line: &[u8]) {
    loop {
        *now += 1_000;
        let asked = pull(link, ctl, *now);
        if asked == b"get_down\r" {
            break;
        }
        if !asked.is_empty() {
            link.on_bytes(*now, b"ok\r", ctl);
        }
    }
    link.on_bytes(*now, line, ctl);
}

#[test]
fn update_percent_keeps_the_maximum_and_a_boot_step_back_turns_red() {
    let mut ctl = ctl();
    let mut link = front(false);
    identify(&mut link, &mut ctl);
    let mut now = 2;
    let mut seen = Vec::new();
    for line in [
        &b"down MIIO_net_change updating 50\r"[..],
        b"down MIIO_net_change updating 51\r",
        b"down MIIO_net_change updating 72\r",
        // The ESP32 restarts and reports its network before the next step.
        b"down MIIO_net_change offline\r",
        b"down MIIO_net_change updating 51\r",
        b"down MIIO_net_change updating 72\r",
        b"down MIIO_net_change updating 80\r",
    ] {
        deliver_down(&mut link, &mut ctl, &mut now, line);
        let p = link.update_progress();
        seen.push((link.net_ui(), p.shown(), p.red()));
    }
    use ui_3h::NetUi::{Connecting, Updating};
    assert_eq!(
        seen,
        [
            (Updating, Some(50), false),
            (Updating, Some(51), false),
            (Updating, Some(72), false),
            (Connecting, Some(72), false),
            (Updating, Some(72), true),
            (Updating, Some(72), true),
            (Updating, Some(80), true),
        ]
    );
    // The confirmation ends the session and releases the LED.
    deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down MIIO_net_change updating 100\r",
    );
    assert_eq!(
        (link.update_progress().shown(), link.update_progress().red()),
        (Some(100), false)
    );
}

#[test]
fn legacy_updating_without_a_percent_shows_an_empty_bar() {
    let mut ctl = ctl();
    let mut link = front(false);
    identify(&mut link, &mut ctl);
    let mut now = 2;
    deliver_down(
        &mut link,
        &mut ctl,
        &mut now,
        b"down MIIO_net_change updating\r",
    );
    assert_eq!(link.net_ui(), ui_3h::NetUi::Updating);
    assert_eq!(link.update_progress().shown(), None);
    assert!(!link.update_progress().red());
    // Out of range or malformed values are refused like an unknown token.
    for bad in [
        &b"down MIIO_net_change updating 101\r"[..],
        b"down MIIO_net_change updating -1\r",
        b"down MIIO_net_change updating 5x\r",
        b"down MIIO_net_change cloud 50\r",
        b"down MIIO_net_change updating 50 1\r",
    ] {
        deliver_down(&mut link, &mut ctl, &mut now, bad);
        assert_eq!(
            link.update_progress().shown(),
            None,
            "{}",
            String::from_utf8_lossy(bad)
        );
    }
    assert_eq!(link.net_ui(), ui_3h::NetUi::Updating);
}

fn ready_to_poll(link: &mut Front, ctl: &mut Controller) {
    identify(link, ctl);
    assert_eq!(pull(link, ctl, 2), b"get_down\r");
}

#[test]
fn miio_update_fw_holds_the_fan_and_hands_over_at_standstill() {
    let mut ctl = ctl();
    let mut link = front(true);
    ready_to_poll(&mut link, &mut ctl);
    assert!(!link.update_hold());
    link.observe_standstill(3, false);
    link.on_bytes(3, b"down update_fw\r", &mut ctl);
    assert!(link.miio_update_requested());
    assert!(link.update_hold());
    assert!(link.take_update_silence());
    assert!(!link.take_update_silence());
    // The application says nothing: the stock bootloader answers the sender.
    assert!(pull(&mut link, &ctl, 4).is_empty());
    assert!(!link.handover_due(4));
    link.observe_standstill(500, true);
    assert!(link.handover_due(500));
}

#[test]
fn miio_update_fw_hands_over_after_the_bound_without_a_standstill() {
    let mut ctl = ctl();
    let mut link = front(false);
    ready_to_poll(&mut link, &mut ctl);
    link.observe_standstill(3, false);
    link.on_bytes(3, b"down update_fw\r", &mut ctl);
    let limit = 3 + link_service::MIIO_UPDATE_STOP_MAX_MS;
    assert_eq!(link.next_deadline_ms(), limit);
    assert!(!link.handover_due(limit - 1));
    assert!(link.handover_due(limit));
}

#[test]
fn no_handover_without_an_update_request() {
    let mut ctl = ctl();
    let mut link = front(false);
    ready_to_poll(&mut link, &mut ctl);
    link.observe_standstill(3, true);
    link.on_bytes(3, b"down none\r", &mut ctl);
    assert!(!link.update_hold());
    assert!(!link.handover_due(100_000));
}

#[test]
fn door_opening_while_on_raises_the_stock_event_once() {
    let mut ctl = ctl();
    ctl.apply(purifier_core::Request::SetPower(true)).unwrap();
    let mut link = front(false);
    identify(&mut link, &mut ctl);
    let open = Snapshot {
        door_open: true,
        ..Snapshot::default()
    };
    let mut out = [0u8; LINE_OUT];
    let line = link
        .poll_tx(2, ctl.settings(), open, &mut out)
        .unwrap_or_default()
        .to_vec();
    assert_eq!(line, b"event_occured 9 2\r");
    link.on_bytes(3, b"ok\r", &mut ctl);
    let line = link
        .poll_tx(3, ctl.settings(), open, &mut out)
        .unwrap_or_default()
        .to_vec();
    assert_eq!(line, b"get_down\r");
}

#[test]
fn cola_string_is_stored_and_a_locked_touch_raises_event_8_1() {
    let mut ctl = ctl();
    let mut link = front(false);
    link.set_stock(Some(stock()));
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(
        3,
        b"down set_properties 15 4 \"abcdefghijklmnopqr\"\r",
        &mut ctl,
    );
    assert_eq!(pull(&mut link, &ctl, 3), b"result 15 4 0\r");
    assert!(link.take_stock_changed());
    assert_eq!(&link.stock().unwrap().cola[..18], b"abcdefghijklmnopqr");
    link.on_bytes(4, b"ok\r", &mut ctl);
    link.child_lock_trigger();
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
fn motor_write_and_reboot_cause_follow_v17() {
    let mut ctl = ctl();
    let mut link = front(false);
    link.set_reboot_cause(3);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 10 8 1200 10 8 100\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 3), b"result 10 8 0 10 8 -4005\r");
    assert_eq!(link.take_motor_set(), Some(1200));
    assert_eq!(link.take_motor_set(), None);
    link.on_bytes(4, b"ok\r", &mut ctl);
    let mut now = 400;
    loop {
        let line = pull(&mut link, &ctl, now);
        if line == b"get_down\r" {
            break;
        }
        link.on_bytes(now, b"ok\r", &mut ctl);
        now += 100;
    }
    link.on_bytes(now + 1, b"down get_properties 15 6\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, now + 1), b"result 15 6 0 3\r");
}

#[test]
fn mb3_mode_and_preset_keys_keep_their_meanings_in_a_split_batch() {
    let mut ctl = ctl();
    let mut link = front(true);
    identify(&mut link, &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 2), b"get_down\r");
    link.on_bytes(3, b"down set_properties 2 4 1 2 5 ", &mut ctl);
    assert_eq!(ctl.settings().mode, Mode::Auto);
    link.on_bytes(4, b"3\r", &mut ctl);
    assert_eq!(pull(&mut link, &ctl, 4), b"result 2 4 0 2 5 0\r");
    assert_eq!(ctl.settings().mode, Mode::Manual);
    assert_eq!(ctl.settings().fan_level, 1);
}
