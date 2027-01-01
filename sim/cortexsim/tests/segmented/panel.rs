//! Exercise the real key pins, emitted digit frames and buzzer waveforms.
//! The simulator exposes the panel RAM, not the application's display model.
use super::{ask, boot, indexed, keys, power_on, press, run, start, Keys, ProductBoard};
use firmware_scenarios::assembly::Display;

fn frame(b: &ProductBoard) -> [u8; 14] {
    let Display::Digits(panel) = &b.display else {
        panic!("missing panel")
    };
    let p = panel.borrow();
    assert!(p.data_bytes >= 14);
    assert_eq!((p.ignored_bytes, p.unknown_commands), (0, 0));
    p.ram
}

pub(super) fn pm_digits(b: &ProductBoard) -> [u8; 3] {
    let ram = frame(b);
    if indexed(b.product.id) {
        [12, 10, 8].map(|i| ram[i] & 127)
    } else {
        [0, 1, 2]
            .map(|digit| (0..7).fold(0, |mask, bit| mask | (((ram[bit * 2] >> digit) & 1) << bit)))
    }
}

fn mode_lights(b: &ProductBoard) -> [bool; 3] {
    let ram = frame(b);
    if indexed(b.product.id) {
        [ram[12] & 128 != 0, ram[13] & 1 != 0, ram[10] & 128 != 0]
    } else {
        [6, 8, 10].map(|i| ram[i] & 8 != 0)
    }
}

profile_tests!(debounce);
fn debounce(id: &str) {
    let mut b = start(id);
    run(&mut b, 200);
    for duration in [4, 12, 28] {
        press(&mut b, 0, duration);
        assert_eq!(b.fan.borrow().run_episodes, 0, "short press started motor");
        assert!(!b.buzzer.borrow().toggling());
    }
    press(&mut b, 0, 35);
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(locked_keys);
fn locked_keys(id: &str) {
    let mut b = boot(id);
    ask(&mut b, "set_properties 8 1 true", "result 8 1 0");
    press(&mut b, 0, 150);
    assert_eq!(b.fan.borrow().run_episodes, 0, "locked key changed power");
    // Remote requests remain usable when the physical keys are inhibited.
    power_on(&mut b);
    for key in [0, 1] {
        press(&mut b, key, 100);
        assert!(!b.buzzer.borrow().toggling());
    }
    ask(
        &mut b,
        "get_properties 2 1 2 4 8 1",
        "result 2 1 0 true 2 4 0 0 8 1 0 true",
    );
}

profile_tests!(muted);
fn muted(id: &str) {
    let mut b = boot(id);
    ask(&mut b, "set_properties 6 1 false", "result 6 1 0");
    b.set_key(0, true);
    run(&mut b, 150);
    b.set_key(0, false);
    run(&mut b, 25);
    assert!(!b.buzzer.borrow().toggling(), "muted key chirped");
    assert_eq!(b.fan.borrow().run_episodes, 1);
    ask(
        &mut b,
        "get_properties 6 1 2 1",
        "result 6 1 0 false 2 1 0 true",
    );
}

profile_tests!(settled_startup_feedback);
fn settled_startup_feedback(id: &str) {
    for audible in [false, true] {
        let mut b = start(id);
        let mut eeprom = vec![0; 8192];
        if indexed(id) {
            for (address, value) in [
                (11, 1),
                (12, u8::from(audible)),
                (17, 1),
                (18, 7),
                (21, 0),
                (24, 2),
            ] {
                eeprom[address] = value;
            }
        } else {
            // Valid records from the sparse storage fixture. A CRC-16/XMODEM
            // of 0x1021 follows the enabled buzzer byte in little-endian order.
            if audible {
                eeprom[32..35].copy_from_slice(&[1, 0x21, 0x10]);
            }
            eeprom[96..99].copy_from_slice(&[6, 198, 96]);
            eeprom[160..163].copy_from_slice(&[1, 33, 16]);
            eeprom[256..260].copy_from_slice(&[105, 6, 116, 209]); // 1641 RPM
        }
        b.ee.borrow_mut().load(&eeprom);

        let from = b.now_ps();
        // Catch any tone prior to the second EEPROM read, independent of how
        // quickly the controller clocks settle.
        let expected_reads = if indexed(id) { 14 } else { 10 };
        for _ in 0..300 {
            if b.ee.borrow().reads >= expected_reads {
                break;
            }
            assert!(
                !b.buzzer.borrow().toggling(),
                "startup sounded before verified settings"
            );
            run(&mut b, 1);
        }
        assert_eq!(b.ee.borrow().reads, expected_reads);
        run(&mut b, 3000);
        let duration_us = b.buzzer.borrow().toggling_ps(from, b.now_ps()) / 1_000_000;
        if audible {
            assert!(
                (97_000..=103_000).contains(&duration_us),
                "startup cue lasted {duration_us} µs"
            );
        } else {
            assert_eq!(duration_us, 0, "muted startup sounded");
        }
        assert_eq!(b.fan.borrow().run_episodes, 0);
    }
}

profile_tests!(remote_and_contact_feedback);
fn remote_and_contact_feedback(id: &str) {
    let mut b = boot(id);
    assert!(
        !b.buzzer.borrow().toggling(),
        "startup sounded a settings change"
    );
    ask(&mut b, "set_properties 6 1 true", "result 6 1 0");
    assert!(!b.buzzer.borrow().toggling(), "enabling feedback sounded");
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    assert!(
        (b.buzzer.borrow().freq_hz() - 2445.).abs() < 5.,
        "remote ON cue missing"
    );
    run(&mut b, 150);
    assert!(!b.buzzer.borrow().toggling());
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert!(
        (b.buzzer.borrow().freq_hz() - 2445.).abs() < 5.,
        "opening cue missing"
    );
    run(&mut b, 120);
    b.set_guard(false);
    run(&mut b, 20);
    assert!(
        (b.buzzer.borrow().freq_hz() - 2445.).abs() < 5.,
        "closing cue missing"
    );
    run(&mut b, 120);
    assert_eq!(b.fan.borrow().run_episodes, 1);
    ask(&mut b, "set_properties 6 1 false", "result 6 1 0");
    ask(&mut b, "set_properties 2 1 true", "result 2 1 0");
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    b.set_guard(false);
    run(&mut b, 20);
    assert!(!b.buzzer.borrow().toggling(), "muted events sounded");
}

profile_tests!(chirp_on_release);
fn chirp_on_release(id: &str) {
    let mut b = start(id);
    run(&mut b, 300);
    b.set_key(0, true);
    run(&mut b, 100);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    assert!(!b.buzzer.borrow().toggling());
    b.set_key(0, false);
    run(&mut b, 15);
    assert!((b.buzzer.borrow().freq_hz() - 2445.).abs() < 5.);
    run(&mut b, 100);
    assert!(!b.buzzer.borrow().toggling());
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(mode_sequence);
fn mode_sequence(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    let key = usize::from(keys(id) != Keys::Combined);
    for (mode, flags) in [
        (1, [false, true, false]),
        (2, [false, false, true]),
        (0, [true, false, false]),
    ] {
        press(&mut b, key, 100);
        run(&mut b, 100);
        assert_eq!(mode_lights(&b), flags);
        ask(
            &mut b,
            "get_properties 2 4",
            &format!("result 2 4 0 {mode}"),
        );
    }
    assert_eq!(
        b.fan.borrow().run_episodes,
        1,
        "mode change interrupted drive"
    );
}

profile_tests!(power_hold);
fn power_hold(id: &str) {
    let mut b = start(id);
    run(&mut b, 250);
    press(&mut b, 0, 150);
    b.set_key(0, true);
    run(&mut b, 2100);
    assert!(b.fan.borrow().clock_hz() > 0);
    b.set_key(0, false);
    run(&mut b, 150);
    let expected = keys(id) != Keys::Combined;
    assert_eq!(b.fan.borrow().clock_hz() > 0, expected);
    if expected {
        press(&mut b, 0, 90);
        assert_eq!(b.fan.borrow().clock_hz(), 0);
    }
    ask(
        &mut b,
        "get_properties 2 1 2 4",
        "result 2 1 0 false 2 4 0 0",
    );
}

profile_tests!(press_inside_open_contact);
fn press_inside_open_contact(id: &str) {
    let mut b = start(id);
    b.set_guard(true);
    run(&mut b, 150);
    b.set_key(0, true);
    run(&mut b, 100);
    b.set_guard(false);
    run(&mut b, 100);
    b.set_key(0, false);
    run(&mut b, 100);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    assert!(!b.buzzer.borrow().toggling());
    press(&mut b, 0, 100);
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(power_off_blanks_panel);
fn power_off_blanks_panel(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    run(&mut b, 250);
    assert_eq!(pm_digits(&b), [0x3f, 7, 0x66]);
    ask(&mut b, "set_properties 2 1 false", "result 2 1 0");
    run(&mut b, 150);
    assert_eq!(frame(&b), [0; 14]);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
}

profile_tests!(brightness_extremes);
fn brightness_extremes(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    let (param, max, level) = if indexed(id) {
        ("13 2", 2, 3)
    } else {
        ("7 2", 8, 7)
    };
    for brightness in [0, max] {
        ask(
            &mut b,
            &format!("set_properties {param} {brightness}"),
            &format!("result {param} 0"),
        );
        run(&mut b, 200);
        let Display::Digits(display) = &b.display else {
            unreachable!()
        };
        if brightness == 0 {
            assert_eq!(frame(&b), [0; 14]);
        } else {
            assert!(display.borrow().on);
            assert_eq!(display.borrow().level, level);
            assert_eq!(mode_lights(&b), [true, false, false]);
        }
        assert!(b.fan.borrow().clock_hz() > 0);
    }
}

profile_tests!(separate_display_enable, mb4, mb4a);
fn separate_display_enable(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    ask(
        &mut b,
        "set_properties 7 2 6 7 1 false",
        "result 7 2 0 7 1 0",
    );
    run(&mut b, 150);
    assert_eq!(frame(&b), [0; 14]);
    ask(&mut b, "set_properties 7 1 true", "result 7 1 0");
    run(&mut b, 150);
    assert_eq!(pm_digits(&b), [0x3f, 7, 0x66]);
    let Display::Digits(display) = &b.display else {
        unreachable!()
    };
    assert_eq!(display.borrow().level, 5);
}

profile_tests!(brightness_key, mb4);
fn brightness_key(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    ask(&mut b, "set_properties 7 2 8", "result 7 2 0");
    for expected in [3, 0, 8] {
        press(&mut b, 1, 100);
        ask(
            &mut b,
            "get_properties 7 2 2 4",
            &format!("result 7 2 0 {expected} 2 4 0 0"),
        );
    }
}

profile_tests!(lock_hold, mb4a);
fn lock_hold(id: &str) {
    let mut b = start(id);
    run(&mut b, 200);
    press(&mut b, 1, 4900);
    ask(&mut b, "get_properties 8 1", "result 8 1 0 false");
    for lock in [true, false] {
        b.set_key(1, true);
        run(&mut b, 5100);
        ask(
            &mut b,
            "get_properties 8 1",
            &format!("result 8 1 0 {}", !lock),
        );
        b.set_key(1, false);
        run(&mut b, 100);
        ask(
            &mut b,
            "get_properties 8 1",
            &format!("result 8 1 0 {lock}"),
        );
    }
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

profile_tests!(local_unlock, rmb1);
fn local_unlock(id: &str) {
    let mut b = boot(id);
    ask(&mut b, "set_properties 8 1 true", "result 8 1 0");
    // A short hold cannot unlock. A complete hold takes effect even
    // before release, leaving power and mode untouched.
    press(&mut b, 1, 6900);
    ask(&mut b, "get_properties 8 1", "result 8 1 0 true");
    b.set_key(1, true);
    run(&mut b, 7100);
    ask(
        &mut b,
        "get_properties 8 1 2 1 2 4",
        "result 8 1 0 false 2 1 0 false 2 4 0 0",
    );
    b.set_key(1, false);
    run(&mut b, 150);
    ask(
        &mut b,
        "get_properties 8 1 2 1 2 4",
        "result 8 1 0 false 2 1 0 false 2 4 0 0",
    );
    assert_eq!(b.fan.borrow().run_episodes, 0, "unlock started the motor");
}

profile_tests!(wake_before_mode, rmb1);
fn wake_before_mode(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    ask(&mut b, "set_properties 13 2 0", "result 13 2 0");
    run(&mut b, 150);
    assert_eq!(frame(&b), [0; 14]);
    press(&mut b, 1, 125);
    assert_eq!(mode_lights(&b), [true, false, false]);
    ask(&mut b, "get_properties 13 2 2 4", "result 13 2 0 0 2 4 0 0");
    press(&mut b, 1, 125);
    assert_eq!(mode_lights(&b), [false, true, false]);
    b.set_guard(true);
    run(&mut b, 120);
    assert_eq!(frame(&b), [0; 14]);
    b.set_guard(false);
    run(&mut b, 500);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    power_on(&mut b);
    assert_eq!(frame(&b), [0; 14]);
}

fn identify(id: &str) -> ProductBoard {
    let mut b = boot(id);
    assert_eq!(frame(&b), [0; 14]);
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    let advertised = super::reply(&mut b, "get_properties 91 2");
    let capabilities: u16 = advertised
        .strip_prefix("result 91 2 0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(capabilities & 64, 64, "Identify not advertised");
    ask(&mut b, "set_properties 91 21 3", "result 91 21 0");
    assert!(
        (b.buzzer.borrow().freq_hz() - 2445.).abs() < 5.,
        "Identify chirp missing"
    );
    run(&mut b, 150);
    let Display::Digits(display) = &b.display else {
        unreachable!()
    };
    assert!(display.borrow().on);
    assert_eq!(display.borrow().level, if indexed(id) { 3 } else { 7 });
    assert_eq!(pm_digits(&b), [0x40; 3], "Identify segment pattern");
    assert!(!b.buzzer.borrow().toggling());
    b
}

profile_tests!(identify_duration);
fn identify_duration(id: &str) {
    let mut b = identify(id);
    for half_second in 1..=6 {
        run(&mut b, 500);
        let expected = if half_second % 2 == 0 && half_second < 6 {
            [0x40; 3]
        } else {
            [0; 3]
        };
        assert_eq!(pm_digits(&b), expected, "Identify phase {half_second}");
        assert!(!b.buzzer.borrow().toggling());
    }
    assert_eq!(frame(&b), [0; 14]);
    assert_eq!(b.fan.borrow().run_episodes, 0);
    ask(
        &mut b,
        "get_properties 2 1 6 1",
        "result 2 1 0 false 6 1 0 true",
    );
    assert_eq!(b.ee.borrow().data_writes, 0);
}

profile_tests!(identify_cancel);
fn identify_cancel(id: &str) {
    let mut b = identify(id);
    ask(&mut b, "set_properties 91 21 0", "result 91 21 0");
    run(&mut b, 150);
    assert_eq!(frame(&b), [0; 14]);
    ask(&mut b, "set_properties 91 21 601", "result 91 21 -4005");
    run(&mut b, 1100);
    assert_eq!(frame(&b), [0; 14]);
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

profile_tests!(identify_peer_loss);
fn identify_peer_loss(id: &str) {
    let mut b = identify(id);
    ask(&mut b, "set_properties 91 21 600", "result 91 21 0");
    b.host.silent = true;
    run(&mut b, 3600);
    // Cover a complete blink cycle so a black phase cannot look like
    // successful cancellation.
    for _ in 0..6 {
        run(&mut b, 200);
        assert_eq!(frame(&b), [0; 14]);
    }
    assert_eq!(b.fan.borrow().run_episodes, 0);
}
