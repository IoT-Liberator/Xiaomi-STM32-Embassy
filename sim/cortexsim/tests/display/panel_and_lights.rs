//! The keys that reset, the pictures on the display and the lights of the panel.

use crate::harness::golden;
use crate::harness::{
    image::{transfer_with_manual_particles, transfer_with_tag},
    sim::{MiioLink, Sim},
};

/// Two keys held for eight seconds: our companion never gets `restore`, which it
/// takes for a factory reset.
pub fn sends_our_companion_no_restore_when_two_keys_are_held() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_manual_particles(id);
    s.establish();
    assert_eq!(s.get(91, 1), "1");
    s.press_and_release(s.panel().pair, 8000);
    s.run(2000);
    assert!(
        s.b.host.lines_since("restore", 0).is_empty(),
        "restore to our companion"
    );
}

/// The brightness key held for 7 s: an original host is told to forget its
/// network, ours is asked for a pairing window instead.
pub fn resets_the_network_of_an_original_host() {
    let id = crate::harness::image::reference_board_id();
    let hold = |s: &mut Sim, ms: u64| {
        s.press_and_release(s.panel().rear, ms);
        s.run(1500);
    };
    let restores = |s: &Sim| s.b.host.lines_since("restore", 0).len();
    let mut s = transfer_with_tag(id, |_| {});
    s.wait_line("get_down", 4000, 0).unwrap();
    s.run(5000);
    hold(&mut s, 7300);
    assert_eq!(restores(&s), 0, "too early to know the host");
    s.run(25_000);
    hold(&mut s, 6700);
    assert_eq!(restores(&s), 0, "let go too early");
    hold(&mut s, 7300);
    assert_eq!(restores(&s), 1);
    assert!(s.b.host.events_since(91, 1, 0).is_empty());

    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    s.run(40_000);
    hold(&mut s, 7300);
    assert_eq!(
        (restores(&s), s.b.host.events_since(91, 1, 0).len()),
        (0, 1)
    );
    // Quiet for a while, and back.
    s.b.host.silent = true;
    s.run(10_000);
    hold(&mut s, 7300);
    s.b.host.silent = false;
    s.run(40_000);
    hold(&mut s, 7300);
    assert_eq!(restores(&s), 0);
}

/// The frames that reach the panel are the reference pictures of the model.
pub fn shows_the_pictures_of_the_model() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_manual_particles(id);
    let model = match id {
        "mb5" => "4",
        "vb4" => "4pro",
        "meb1" => "elite",
        _ => "za1",
    };
    s.establish();
    s.set(2, 1, "true");
    // Past the boot logo and the filter.
    s.run(8000);
    let shown = |s: &Sim, name: &str| {
        let (_, golden) = golden(&format!("{model}_{name}"));
        let diff =
            s.b.display
                .frame()
                .iter()
                .zip(&golden)
                .filter(|(a, b)| a != b)
                .count();
        assert_eq!(diff, 0, "{id}: {diff} pixels differ from {name}");
    };
    let door = if id == "meb1" { "cover" } else { "door" };
    s.b.set_guard(true);
    s.run(300);
    shown(&s, door);
    s.b.set_guard(false);
    s.run(300);
    if s.is_4_or_4_pro() {
        s.b.set_lid(true);
        s.run(300);
        shown(&s, "cover");
    }
}

pub fn shows_the_air_in_two_lights() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let duty = |s: &Sim| {
        let d: Vec<u32> =
            s.b.indicators
                .iter()
                .map(|i| (i.borrow().duty() * 100.0).round() as u32)
                .collect();
        // The 4 Pro's first one is not used.
        if d.len() == 3 {
            if id == "vb4" {
                (d[1], d[2])
            } else {
                (d[0], d[2])
            }
        } else {
            panic!("{d:?}")
        }
    };
    s.establish();
    s.run(1000);
    assert_eq!(duty(&s), (0, 0));
    s.set(2, 1, "true");
    s.set(13, 2, "2");
    for (pm, full, dim) in [
        (10, (4, 0), (3, 0)),
        (30, (6, 9), (2, 3)),
        (50, (1, 9), (1, 4)),
        (120, (0, 7), (0, 3)),
    ] {
        s.b.pms.borrow_mut().pm25 = pm;
        s.run(2500);
        assert_eq!(duty(&s), full, "{pm}");
        s.set(13, 2, "1");
        s.run(300);
        assert_eq!(duty(&s), dim, "{pm}");
        s.set(13, 2, "2");
    }
    s.set(2, 1, "false");
    s.run(300);
    assert_eq!(duty(&s), (0, 0));
}

/// Elite and Smartmi: three channels show the air, the others light the keys.
pub fn shows_the_air_and_lights_its_keys() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    let duty = |s: &Sim| -> Vec<u32> {
        s.b.indicators
            .iter()
            .map(|i| (i.borrow().duty() * 100.0).round() as u32)
            .collect()
    };
    let elite = id == "meb1";
    // Per PM2.5 the lights at full and at reduced brightness.
    let bands: [(u16, &[u32], &[u32]); 4] = if elite {
        [
            (10, &[0, 0, 70, 100, 100], &[0, 0, 14, 10, 10]),
            (30, &[100, 50, 40, 100, 100], &[20, 10, 8, 10, 10]),
            (50, &[100, 15, 5, 100, 100], &[20, 3, 1, 10, 10]),
            (120, &[0, 100, 0, 100, 100], &[0, 20, 0, 10, 10]),
        ]
    } else {
        [
            (10, &[30, 0, 0, 70], &[15, 0, 0, 50]),
            (30, &[30, 0, 0, 70], &[15, 0, 0, 50]),
            (50, &[0, 30, 0, 70], &[0, 15, 0, 50]),
            (120, &[0, 0, 30, 70], &[0, 0, 15, 50]),
        ]
    };
    let (dark, off): (&[u32], &[u32]) = if elite {
        (&[0, 0, 0, 10, 10], &[0, 0, 0, 0, 10])
    } else {
        (&[0, 0, 0, 10], &[0, 0, 0, 10])
    };
    // The Smartmi counts its brightness down.
    let (brightness, [bright, dimmed, none]) = if elite {
        ((13, 2), ["2", "1", "0"])
    } else {
        ((6, 1), ["0", "1", "2"])
    };
    // Nothing flashes before the settings are known.
    for _ in 0..400 {
        s.run(5);
        assert!(
            duty(&s)[..3] == [0; 3] && (duty(&s) == off || duty(&s).iter().all(|d| *d == 0)),
            "{:?}",
            duty(&s)
        );
    }
    s.establish();
    s.set(2, 1, "true");
    s.set(brightness.0, brightness.1, bright);
    for (pm, full, dim) in bands {
        s.b.pms.borrow_mut().pm25 = pm;
        s.run(2500);
        for (level, expected) in [(dimmed, dim), (none, dark), (bright, full)] {
            s.set(brightness.0, brightness.1, level);
            s.run(300);
            assert_eq!(duty(&s), expected, "{id} at {pm}, brightness {level}");
        }
    }
    let lit = bands[3].1;
    s.b.set_guard(true);
    s.run(100);
    assert_eq!(duty(&s), off, "open door");
    s.b.set_guard(false);
    s.set(2, 1, "true");
    s.run(4000);
    assert_eq!(duty(&s), lit);
    s.set(2, 1, "false");
    s.run(300);
    assert_eq!(duty(&s), off, "switched off");
    // A motor that stands still for good: the panel shows the fault, the light no air.
    s.set(2, 1, "true");
    s.run(4000);
    let now = s.b.now_ps();
    s.b.fan.borrow_mut().set_stalled(now, true);
    let mut waited = 0;
    while s.get(91, 3).parse::<u32>().unwrap() & 2 == 0 {
        s.run(1000);
        waited += 1;
        assert!(waited < 200, "the motor fault does not latch");
    }
    s.run(300);
    assert_eq!(duty(&s), off, "motor fault");
    s.run(3000);
    let line = if elite { (0, 0) } else { (0, 15) };
    assert!(!s.level(line), "the sensor runs on after the motor fault");
    confirm_restart(&mut s);
}

pub fn restarts_a_stalled_fan_only_from_the_panel() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    s.set(2, 1, "true");
    s.run(8000);
    assert!(s.clock() > 0);
    let now = s.b.now_ps();
    s.b.fan.borrow_mut().set_stalled(now, true);
    s.run(60_000);
    assert_ne!(
        s.get(91, 3).parse::<u32>().unwrap() & 2,
        0,
        "missing motor fault"
    );
    confirm_restart(&mut s);
}

fn confirm_restart(s: &mut Sim) {
    s.b.fan.borrow_mut().stalled = false;
    s.set(2, 1, "false");
    s.set(2, 1, "true");
    s.run(1500);
    assert_eq!(s.clock(), 0, "a host power cycle cleared the motor fault");
    let panel = s.panel();
    let press = |s: &mut Sim, key, duration| {
        s.press_and_release(key, duration);
        s.run(500);
    };
    let runs = s.b.fan.borrow().run_episodes;
    press(s, panel.mode, 3400);
    s.run(5100);
    press(s, panel.mode, 200);
    assert_eq!(
        s.b.fan.borrow().run_episodes,
        runs,
        "expired restart prompt"
    );

    press(s, panel.mode, 3400);
    press(s, panel.rear, 200);
    press(s, panel.mode, 200);
    assert_eq!(
        s.b.fan.borrow().run_episodes,
        runs,
        "cancelled restart prompt"
    );

    press(s, panel.mode, 3400);
    assert_eq!(s.clock(), 0, "hold without confirmation restarted the fan");
    press(s, panel.mode, 200);
    s.run(2500);
    assert!(s.clock() > 0, "panel confirmation did not restart the fan");
}

/// The power key at the unit can clear a latch. Smartmi shares it with Mode.
pub fn a_local_power_cycle_clears_the_motor_latch() {
    let id = crate::harness::image::reference_board_id();
    let mut s = transfer_with_tag(id, |_| {});
    s.establish();
    s.set(2, 1, "true");
    s.run(8000);
    assert!(s.clock() > 0);
    let now = s.b.now_ps();
    s.b.fan.borrow_mut().set_stalled(now, true);
    s.run(60_000);
    assert_ne!(
        s.get(91, 3).parse::<u32>().unwrap() & 2,
        0,
        "missing motor fault"
    );
    s.b.fan.borrow_mut().stalled = false;
    let power = |s: &mut Sim, duration| {
        s.press_and_release(1, duration);
        s.run(500);
    };
    let off_ms = if s.panel().mode == 1 { 2300 } else { 200 };
    power(&mut s, off_ms);
    assert_eq!(s.get(2, 1), "false");
    assert_eq!(s.clock(), 0);
    power(&mut s, 200);
    s.run(2500);
    assert_eq!(s.get(2, 1), "true");
    assert_eq!(
        s.get(91, 3).parse::<u32>().unwrap() & 2,
        0,
        "local power cycle did not clear the fault"
    );
    assert!(s.clock() > 0);
}

/// The 3H has one PWM lamp per band. Read the actual pin waveforms, using
/// independent duty and timing expectations from the reference scenario.
pub fn the_air_band_selects_one_pwm_lamp_and_follows_brightness() {
    let mut s = crate::harness::image::slot_with_host();
    {
        let mut sensor = s.b.pms.borrow_mut();
        sensor.header = 0x43;
        sensor.pm25 = 10;
    }
    s.establish();

    fn wait_lamps(s: &mut crate::harness::sim::Sim, expected: [u32; 3], timeout_ms: u64) {
        let mut measured = [0; 3];
        for _ in 0..timeout_ms / 100 {
            s.run(100);
            measured = std::array::from_fn(|index| {
                (s.b.indicators[index].borrow().duty() * 100.0).round() as u32
            });
            if measured == expected {
                return;
            }
        }
        panic!("lamps at {measured:?} percent after {timeout_ms} ms, expected {expected:?}");
    }

    wait_lamps(&mut s, [10, 0, 0], 4000);
    assert!(
        s.b.indicators[0].borrow().toggling(),
        "green is held at a level"
    );
    // The local lamps use the shared bands. On this curve orange includes
    // 90 µg/m³, while the former 3H-specific band included 130 µg/m³.
    s.b.pms.borrow_mut().pm25 = 90;
    wait_lamps(&mut s, [0, 10, 0], 90_000);
    s.b.pms.borrow_mut().pm25 = 300;
    wait_lamps(&mut s, [0, 0, 10], 90_000);
    s.change(6, 1, "1");
    wait_lamps(&mut s, [0, 0, 3], 4000);
    s.change(6, 1, "2");
    wait_lamps(&mut s, [0, 0, 0], 4000);
    s.change(6, 1, "0");
    wait_lamps(&mut s, [0, 0, 10], 4000);
    s.change(2, 2, "false");
    wait_lamps(&mut s, [0, 0, 0], 4000);
}
