//! Independent boundary values from the three reference controller runs.
use miot_session::{
    Frame, Link, Properties,
    Value::{Bool, Int, Text},
};
use purifier::segmented::Controller;
use purifier_core::Mode;
use purifier_f0_boards::{BoardProfile, MB4, MB4A, RMB1};

fn running(board: &'static BoardProfile) -> Controller {
    let mut unit = Controller::new(board);
    assert_eq!(unit.clock_hz(), 0);
    unit.write_numeric(2, 1, Bool(true)).unwrap();
    unit
}

#[test]
fn pm_sweeps_in_both_directions() {
    for (profile, points) in [
        (
            &MB4,
            [
                (35, 97),
                (36, 212),
                (74, 212),
                (75, 312),
                (115, 312),
                (116, 400),
                (149, 400),
                (150, 425),
                (249, 425),
                (250, 500),
            ],
        ),
        (
            &MB4A,
            [
                (35, 97),
                (36, 212),
                (74, 212),
                (75, 312),
                (115, 312),
                (116, 400),
                (149, 400),
                (150, 425),
                (249, 425),
                (250, 500),
            ],
        ),
        (
            &RMB1,
            [
                (20, 105),
                (21, 130),
                (35, 130),
                (36, 230),
                (55, 230),
                (56, 279),
                (100, 279),
                (101, 379),
                (150, 379),
                (151, 474),
            ],
        ),
    ] {
        let mut unit = running(profile);
        for (pm, hz) in points.into_iter().chain(points.into_iter().rev()) {
            unit.particles(Some(pm));
            assert_eq!(unit.clock_hz(), hz);
        }
    }
}

#[test]
fn favorite_range_and_rejected_writes() {
    for profile in [&MB4, &MB4A] {
        let mut unit = running(profile);
        unit.write_numeric(2, 4, Int(2)).unwrap();
        for (rpm, hz) in [(300, 75), (1300, 325), (2000, 500), (2200, 550)] {
            unit.write_numeric(9, 3, Int(rpm)).unwrap();
            assert_eq!(unit.clock_hz(), hz);
        }
        for rpm in [299, 2201] {
            assert_eq!(unit.write_numeric(9, 3, Int(rpm)), Err(-4003));
            assert_eq!(unit.clock_hz(), 550);
        }
        assert_eq!(unit.read_numeric(2, 2), Ok(Text("null")));
        assert_eq!(unit.read_numeric(3, 1), Err(-4005));
    }
    let mut unit = running(&RMB1);
    unit.write_numeric(2, 4, Int(2)).unwrap();
    for (i, hz) in [
        105, 130, 155, 180, 205, 230, 254, 279, 305, 329, 355, 379, 405, 448, 474,
    ]
    .into_iter()
    .enumerate()
    {
        unit.write_numeric(9, 11, Int(i as i32)).unwrap();
        assert_eq!(unit.clock_hz(), hz);
    }
    assert_eq!(unit.write_numeric(9, 11, Int(15)), Err(-4005));
    assert_eq!(unit.clock_hz(), 474);
}

#[test]
fn interlocks_take_priority_over_lock_and_remote_commands() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        unit.set_cloud(true);
        unit.write_numeric(8, 1, Bool(true)).unwrap();
        let settings = unit.settings();
        unit.release(0, 200);
        unit.release(1, 200);
        assert_eq!(unit.settings(), settings);
        unit.contact(true);
        assert_eq!(unit.take_event(), Some((9, 3)));
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        unit.contact(false);
        assert_eq!(unit.clock_hz(), 0);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert!(unit.clock_hz() > 0);
        unit.stall();
        assert_eq!(unit.take_event(), Some((9, 1)));
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(unit.clock_hz(), 0);
    }
}

#[test]
fn combined_key_and_separate_keys_have_different_hold_actions() {
    let mut unit = running(&MB4);
    unit.release(0, 200);
    assert_eq!(unit.settings().mode, Mode::Sleep);
    unit.release(1, 200);
    assert_eq!(unit.settings().brightness, 3);
    unit.release(0, 3000);
    assert!(!unit.settings().power);
    let mut later = running(&MB4A);
    later.release(1, 4600);
    assert!(!later.settings().child_lock);
    later.release(1, 5300);
    assert!(later.settings().child_lock);
    later.release(1, 5300);
    assert!(!later.settings().child_lock);
    let mut lite = running(&RMB1);
    lite.write_numeric(13, 2, Int(0)).unwrap();
    assert_eq!(lite.display().ram, [0; 14]);
    lite.release(1, 200);
    assert_eq!(lite.settings().mode, Mode::Auto);
    assert_eq!(lite.display().level, 1);
    lite.release(1, 200);
    assert_eq!(lite.settings().mode, Mode::Sleep);
    lite.release(0, 200);
    assert!(!lite.settings().power);
    assert!(lite.display().on);
}

fn receive(link: &mut Link, unit: &mut Controller, now: u64, bytes: &[u8]) -> Option<Frame> {
    bytes.iter().find_map(|&byte| link.receive(byte, now, unit))
}

#[test]
fn only_polled_commands_are_accepted_and_updates_remain_unavailable() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Controller::new(profile);
        let mut link = Link::new(unit.identity());
        assert!(receive(&mut link, &mut unit, 0, b"down set_properties 2 1 true\r").is_none());
        assert_eq!(unit.clock_hz(), 0);
        assert!(link.poll(0).unwrap().as_bytes().starts_with(b"model "));
        for _ in 0..3 {
            receive(&mut link, &mut unit, 1, b"ok\r").unwrap();
        }
        receive(&mut link, &mut unit, 2, b"offline\r");
        for (i, cmd) in [
            "down update_fw",
            "down update_fw auto",
            "down update_fw force",
        ]
        .iter()
        .enumerate()
        {
            let now = 500 * (i as u64 + 1);
            assert_eq!(link.poll(now).unwrap().as_bytes(), b"get_down\r");
            let reply =
                receive(&mut link, &mut unit, now + 1, format!("{cmd}\r").as_bytes()).unwrap();
            assert_eq!(reply.as_bytes(), b"error \"command error\" -5001\r");
            receive(&mut link, &mut unit, now + 2, b"ok\r");
        }
        assert_eq!(unit.clock_hz(), 0);
    }
}

#[test]
fn an_interlock_ends_the_temporary_display_wake() {
    for stall in [false, true] {
        let mut unit = running(&RMB1);
        unit.write_numeric(13, 2, Int(0)).unwrap();
        unit.release(1, 200);
        assert_eq!(unit.display().level, 1);
        if stall {
            unit.stall();
        } else {
            unit.contact(true);
            unit.contact(false);
        }
        unit.release(0, 200);
        assert!(unit.settings().power);
        assert_eq!(unit.display().ram, [0; 14]);
        unit.release(1, 200);
        assert_eq!(unit.settings().mode, Mode::Auto);
        assert_eq!(unit.display().level, 1);
    }
}

#[test]
fn a_key_pressed_behind_an_open_contact_is_not_a_restart() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        unit.contact(true);
        unit.sample_keys(100, [true, false]);
        unit.contact(false);
        unit.sample_keys(200, [true, false]);
        unit.sample_keys(300, [false, false]);
        assert_eq!(unit.clock_hz(), 0);
        unit.sample_keys(400, [true, false]);
        unit.sample_keys(600, [false, false]);
        assert!(unit.clock_hz() > 0);
    }
}
