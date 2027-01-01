//! Speed requests, interlocks, sensors and panel gestures.
use super::*;

/// Drive each control pass with a fresh frame, covering the 60 s mean and
/// the 35.2 s worst-case downward ramp before inspecting a settled speed.
fn hold_particles(inputs: &mut Polling, unit: &mut Appliance<Numeric>, now: &mut u64, pm: u16) {
    for _ in 0..1000 {
        *now += 100;
        unit.particles(Some((*now, pm)));
        // No radio or feedback sampling is needed to advance the local curve.
        unit.demand_rpm(*now, inputs, true);
    }
}

#[test]
fn pm_sweeps_in_both_directions() {
    // Normalized RPM from the 388–2000 and 420–1896 spans using the
    // common PM2.5 anchors at 0, 20, 35, 55, 100 and 150 µg/m³.
    let points = [
        (0, 388, 420),
        (10, 670, 678),
        (20, 952, 936),
        (21, 974, 956),
        (35, 1279, 1236),
        (36, 1286, 1242),
        (55, 1410, 1356),
        (56, 1414, 1360),
        (74, 1493, 1432),
        (75, 1498, 1436),
        (100, 1607, 1536),
        (101, 1615, 1543),
        (115, 1725, 1644),
        (116, 1733, 1651),
        (125, 1804, 1716),
        (149, 1992, 1889),
        (150, 2000, 1896),
        (151, 2000, 1896),
        (249, 2000, 1896),
        (250, 2000, 1896),
    ];
    // One percent of the reference span, rounded in RPM. A difference of
    // exactly that size must move the accepted target, so allow one RPM less.
    for (profile, lite, dead_band_rpm, expected_74_rpm) in [
        (&MB4, false, 16, 1493),
        (&MB4A, false, 16, 1493),
        (&RMB1, true, 15, 1432),
    ] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
        let mut now = 0;
        hold_particles(&mut inputs, &mut unit, &mut now, 74);
        assert_eq!(
            unit.demand_rpm(now, &mut inputs, true).unwrap().get(),
            expected_74_rpm
        );
        // A 1 µg/m³ rise here changes the ideal target by 5 RPM on 3C
        // and 4 RPM on 4 Lite. Both changes are inside the dead band.
        hold_particles(&mut inputs, &mut unit, &mut now, 75);
        assert_eq!(
            unit.demand_rpm(now, &mut inputs, true).unwrap().get(),
            expected_74_rpm
        );

        let tolerance = dead_band_rpm - 1;
        for (pm, three_c_rpm, lite_rpm) in points.into_iter().chain(points.into_iter().rev()) {
            let target = if lite { lite_rpm } else { three_c_rpm };
            let expected = (target - tolerance)..=(target + tolerance);
            hold_particles(&mut inputs, &mut unit, &mut now, pm);
            let measured = unit.demand_rpm(now, &mut inputs, true).unwrap().get();
            assert!(
                expected.contains(&measured),
                "{} at {pm} µg/m³: {measured} RPM, expected {expected:?}",
                profile.protocol.radio_id,
            );
        }
    }
}

#[test]
fn favorite_range_and_rejected_writes() {
    for profile in [&MB4, &MB4A] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
        unit.write_numeric(2, 4, Int(2)).unwrap();
        let mut now = 0;
        for (rpm, hz) in [(300, 75), (1300, 325), (2000, 500), (2200, 550)] {
            unit.write_numeric(9, 3, Int(rpm)).unwrap();
            assert_eq!(
                unit.demand_rpm(now, &mut inputs, true).unwrap().get(),
                u16::try_from(rpm).unwrap()
            );
            assert_eq!(inputs.drive_hz(&mut unit, now, false, true), hz);
            now += 500;
        }
        for rpm in [299, 2201] {
            assert_eq!(unit.write_numeric(9, 3, Int(rpm)), Err(-4003));
            assert_eq!(inputs.drive_hz(&mut unit, now, false, true), 550);
        }
        assert_eq!(unit.read_numeric(2, 2), Ok(Text("null")));
        assert_eq!(unit.read_numeric(3, 1), Err(-4005));
    }
    let mut inputs = Polling::new(false);
    let mut unit = running(&RMB1);
    unit.write_numeric(2, 4, Int(2)).unwrap();
    for (i, hz) in [
        105, 130, 155, 180, 205, 230, 254, 279, 305, 329, 355, 379, 405, 448, 474,
    ]
    .into_iter()
    .enumerate()
    {
        unit.write_numeric(9, 11, Int(i as i32)).unwrap();
        assert_eq!(
            inputs.drive_hz(&mut unit, i as u64 * 500, i % 2 == 0, true),
            hz
        );
    }
    assert_eq!(unit.write_numeric(9, 11, Int(15)), Err(-4005));
    assert_eq!(inputs.drive_hz(&mut unit, 7500, false, true), 474);
}

#[test]
fn a_favorite_edit_within_one_clock_step_keeps_the_next_change_available() {
    for profile in [&MB4, &MB4A] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
        unit.write_numeric(2, 4, Int(2)).unwrap();
        // The second edit keeps the 300 Hz clock running. The third can
        // therefore use a new step immediately. Actual changes stay 500 ms apart.
        for (now, rpm, hz) in [
            (100, 1200, 300),
            (600, 1203, 300),
            (601, 1204, 301),
            (1100, 1208, 301),
            (1101, 1208, 302),
        ] {
            unit.write_numeric(9, 3, Int(rpm)).unwrap();
            assert_eq!(unit.read_numeric(9, 3), Ok(Int(rpm)));
            assert_eq!(
                unit.demand_rpm(now, &mut inputs, true).unwrap().get(),
                rpm as u16
            );
            assert_eq!(inputs.drive_hz(&mut unit, now, false, true), hz, "{now} ms");
        }
    }
}

#[test]
fn interlocks_take_priority_over_lock_and_remote_commands() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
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
        assert_eq!(unit.demand_rpm(0, &mut inputs, true), None);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert!(unit.demand_rpm(0, &mut inputs, true).is_some());
        unit.stall();
        assert_eq!(unit.take_event(), Some((9, 1)));
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(unit.demand_rpm(0, &mut inputs, true), None);
    }
}

#[test]
fn only_a_new_feedback_edge_renews_the_running_deadline() {
    for board in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(board);
        let mut inputs = Polling::new(true);
        inputs.drive_hz(&mut unit, 100, true, true);
        inputs.drive_hz(&mut unit, 101, false, true);
        inputs.drive_hz(&mut unit, 6000, true, true);
        inputs.drive_hz(&mut unit, 12000, true, true);
        assert!(unit.demand_rpm(12_000, &mut inputs, true).is_some());
        inputs.drive_hz(&mut unit, 12001, true, true);
        assert!(!unit.settings().power);
        unit.write_numeric(2, 1, Bool(true)).unwrap();
        assert_eq!(unit.demand_rpm(12_001, &mut inputs, true), None);
        unit.release(0, 100);
        assert!(unit.demand_rpm(12_001, &mut inputs, true).is_some());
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
    assert_eq!(lite.display().unwrap().ram, [0; 14]);
    lite.release(1, 200);
    assert_eq!(lite.settings().mode, Mode::Auto);
    assert_eq!(lite.display().unwrap().level, 1);
    lite.release(1, 200);
    assert_eq!(lite.settings().mode, Mode::Sleep);
    lite.release(0, 200);
    assert!(!lite.settings().power);
    assert!(lite.display().unwrap().on);
}

#[test]
fn an_interlock_ends_the_temporary_display_wake() {
    for stall in [false, true] {
        let mut unit = running(&RMB1);
        unit.write_numeric(13, 2, Int(0)).unwrap();
        unit.release(1, 200);
        assert_eq!(unit.display().unwrap().level, 1);
        if stall {
            unit.stall();
        } else {
            unit.contact(true);
            unit.contact(false);
        }
        unit.release(0, 200);
        assert!(unit.settings().power);
        assert_eq!(unit.display().unwrap().ram, [0; 14]);
        unit.release(1, 200);
        assert_eq!(unit.settings().mode, Mode::Auto);
        assert_eq!(unit.display().unwrap().level, 1);
    }
}

#[test]
fn a_key_pressed_behind_an_open_contact_is_not_a_restart() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
        unit.contact(true);
        unit.sample_keys(100, [true, false]);
        unit.contact(false);
        unit.sample_keys(200, [true, false]);
        unit.sample_keys(300, [false, false]);
        assert_eq!(unit.demand_rpm(300, &mut inputs, true), None);
        unit.sample_keys(400, [true, false]);
        unit.sample_keys(600, [false, false]);
        assert!(unit.demand_rpm(600, &mut inputs, true).is_some());
    }
}

#[test]
fn filter_life_starts_volatile_and_only_the_lite_accepts_reset() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = Appliance::with_segments(profile);
        let filter = |u: &Appliance<Numeric>| [1, 3, 4].map(|p| u.read_numeric(4, p));
        if profile == &RMB1 {
            assert_eq!(filter(&unit), [Ok(Int(0)), Ok(Int(1000)), Ok(Int(0))]);
            assert_eq!(unit.write_numeric(4, 3, Int(15)), Err(-4002));
            unit.action(4, 1).unwrap();
            assert_eq!(filter(&unit), [Ok(Int(100)), Ok(Int(0)), Ok(Int(291))]);
            assert_eq!(
                Appliance::with_segments(profile).read_numeric(4, 1),
                Ok(Int(0))
            );
        } else {
            assert_eq!(filter(&unit), [Ok(Int(100)), Ok(Int(0)), Err(-4005)]);
            assert_eq!(unit.write_numeric(4, 3, Int(15)), Err(-4006));
            assert_eq!(unit.action(4, 1), Err(-4006));
        }
    }
}

#[test]
fn feedback_follows_the_rotor_across_power_transitions() {
    for profile in [&MB4, &MB4A, &RMB1] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
        unit.sample_feedback(0, 0);
        unit.sample_feedback(1000, 0);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(0)));
        unit.sample_feedback(2000, 212);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(848)));
        unit.contact(true);
        assert_eq!(unit.demand_rpm(2000, &mut inputs, true), None);
        unit.sample_feedback(3000, 44);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(176)));
        unit.sample_feedback(4000, 0);
        assert_eq!(unit.read_numeric(9, 1), Ok(Int(0)));
    }
}

#[test]
fn reported_particle_warmup_never_enters_control_or_hides_expiry() {
    for (profile, ms) in [(&MB4, 22_120), (&MB4A, 12_220)] {
        let mut unit = running(profile);
        let mut inputs = Polling::new(false);
        for now in (100..ms).step_by(100) {
            unit.particles(Some((now, 74)));
            unit.sample_feedback(now, 0);
            unit.demand_rpm(now, &mut inputs, true);
        }
        unit.sample_feedback(ms - 1, 0);
        assert_eq!(unit.report_value(3, 4), Ok(Int(20)));
        assert_eq!(unit.read_numeric(3, 4), Ok(Int(74)));
        // 20 µg/m³ would hold a 3C at 952 RPM. Both revisions are already
        // above that speed, even when the radio is still reporting 20.
        assert!(unit.demand_rpm(ms - 1, &mut inputs, true).unwrap().get() > 952);

        unit.particles(None);
        assert_eq!(unit.read_numeric(3, 4), Err(-4004));
        unit.sample_feedback(ms, 0);
        assert_eq!(unit.report_value(3, 4), Err(-4004));
        unit.particles(Some((ms, 74)));
        assert_eq!(unit.report_value(3, 4), Ok(Int(74)));
    }
}

#[test]
fn switching_particle_sensors_replaces_both_auto_inputs() {
    use drv_pms::{Kind, Reading, encode};
    for (board, fine, derived, direct) in [
        (&MB4, 952, 1607, 2000),
        (&MB4A, 952, 1607, 2000),
        (&RMB1, 936, 1536, 1896),
    ] {
        let mut unit = running(board);
        let mut inputs = Polling::new(false);
        let mut now = 0;
        for (kind, status, expected) in [
            (Kind::H44, 0xf1, derived),
            (Kind::H43, 0, fine),
            (Kind::H44, 0, direct),
            (Kind::H42, 0, fine),
        ] {
            let mut words = [0; 13];
            words[1] = if kind == Kind::H42 { 33 } else { 20 };
            words[2] = 80;
            words[3] = 42;
            words[12] = status;
            let bytes = encode(Reading::from_words(kind, words));
            for _ in 0..400 {
                now += 100;
                for byte in bytes {
                    unit.particles(inputs.particles(now, Some(byte)));
                }
                unit.demand_rpm(now, &mut inputs, true);
            }
            assert_eq!(unit.read_numeric(3, 4), Ok(Int(20)), "{kind:?}");
            assert_eq!(
                unit.demand_rpm(now, &mut inputs, true).unwrap().get(),
                expected,
                "{kind:?}"
            );
        }
    }
}

#[test]
fn temperature_preference_changes_only_the_panel_digits() {
    let mut unit = running(&RMB1);
    let digits = |frame: purifier::SegmentDisplay| [frame.ram[6] & 127, frame.ram[4] & 127];
    unit.environment(Some((22, 47)));
    assert_eq!(digits(unit.display().unwrap()), [0x5b, 0x5b]);
    unit.write_numeric(14, 1, Int(2)).unwrap();
    assert_eq!(digits(unit.display().unwrap()), [7, 6]); // 71 °F
    assert_eq!(unit.read_numeric(3, 7), Ok(Int(22)));
    unit.environment(Some((38, 47)));
    assert_eq!(digits(unit.display().unwrap()), [0, 0]);
    unit.environment(None);
    assert_eq!(digits(unit.display().unwrap()), [0, 0]);
}

#[test]
fn mode_unlock_is_available_without_a_radio_and_cannot_restart_a_latched_fan() {
    let mut unit = Appliance::with_segments(&RMB1);
    unit.write_numeric(8, 1, Bool(true)).unwrap();
    unit.stall();
    assert!(!unit.sample_keys(0, [false, true]));
    assert!(!unit.sample_keys(6999, [false, true]));
    assert!(unit.settings().child_lock);
    assert!(unit.sample_keys(7000, [false, true]));
    assert!(!unit.settings().child_lock);
    assert!(!unit.sample_keys(7500, [false, true]));
    assert!(!unit.sample_keys(7501, [false, false]));
    assert!(unit.motor_latched());
    assert!(!unit.settings().power);
    assert_eq!(unit.settings().mode, Mode::Auto);
    // The local key can only unlock. The radio owns enabling the lock.
    assert!(!unit.sample_keys(8000, [false, true]));
    assert!(!unit.sample_keys(15000, [false, true]));
    assert!(!unit.sample_keys(15001, [false, false]));
    assert!(!unit.settings().child_lock);
}

#[test]
fn cancelled_unlock_needs_a_new_press() {
    let mut unit = running(&RMB1);
    unit.write_numeric(8, 1, Bool(true)).unwrap();
    unit.sample_keys(0, [false, true]);
    unit.contact(true);
    unit.sample_keys(6500, [false, true]);
    unit.contact(false);
    unit.sample_keys(7100, [false, true]);
    unit.sample_keys(7200, [false, false]);
    assert!(unit.settings().child_lock);
    unit.sample_keys(8000, [true, true]);
    unit.sample_keys(15500, [true, true]);
    unit.sample_keys(15600, [false, false]);
    assert!(unit.settings().child_lock);
    assert!(!unit.settings().power);
}

#[test]
fn a_chord_does_not_count_as_holding_mode_alone() {
    let mut unit = Appliance::with_segments(&RMB1);
    unit.write_numeric(8, 1, Bool(true)).unwrap();
    for (time, keys) in [
        (0, [true, true]),
        (6999, [true, true]),
        (7000, [false, true]),
        (7100, [false, false]),
    ] {
        unit.sample_keys(time, keys);
    }
    assert!(unit.settings().child_lock);
}
