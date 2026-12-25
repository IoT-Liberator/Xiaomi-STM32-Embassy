//! Product speed, Auto, and mode-cycle regression vectors.
use purifier_core::{
    Controller, CurveReject, Mode, Reject, Request, Settings,
    button::Press,
    panel::{Key, action_for, next_mode_for},
    profile::{AirSample, Rpm, SpeedProfile},
};
use purifier_profiles::{MB3, MB5, MEB1, VB4, ZA1};

fn initial(mode: Mode) -> Settings {
    Settings {
        power: true,
        mode,
        favorite_level: 0,
        fan_level: 1,
        brightness: 2,
        buzzer: true,
        child_lock: false,
    }
}

fn demand(ctl: &mut Controller, now: u64, pm: u16, coarse: Option<u16>) -> u16 {
    ctl.demand_rpm(
        now,
        AirSample {
            pm25: Some(pm),
            coarse,
        },
    )
    .map_or(0, Rpm::get)
}

#[test]
fn active_length_controls_restore_requests_and_cadr() {
    for profile in [&MB3, &MEB1, &MB5, &VB4, &ZA1] {
        let s = initial(Mode::Favorite);
        let mut ctl = Controller::for_profile(s, profile).unwrap();
        for (i, &rpm) in profile.favorite_rpm.iter().enumerate() {
            let index = u8::try_from(i).unwrap();
            ctl.apply(Request::SetFavoriteLevel(index)).unwrap();
            assert_eq!(u32::from(demand(&mut ctl, 0, 1, None)), rpm);
            assert_eq!(profile.favorite_index(rpm), Some(index));
            assert_eq!(profile.volume_for(3600, rpm), profile.cadr.map(|v| v[i]));
        }
        let invalid = u8::try_from(profile.favorite_rpm.len()).unwrap();
        let before = ctl.settings();
        assert_eq!(
            ctl.apply(Request::SetFavoriteLevel(invalid)),
            Err(Reject::OutOfRange)
        );
        assert_eq!(ctl.settings(), before);
        assert!(
            Controller::for_profile(
                Settings {
                    favorite_level: invalid,
                    ..s
                },
                profile
            )
            .is_none()
        );
        assert_eq!(profile.favorite_index(1), None);
        assert_eq!(profile.volume_for(3600, 1), None);
        ctl.apply(Request::SetPower(false)).unwrap();
        assert_eq!(demand(&mut ctl, 0, 1, None), 0);
    }
    assert_eq!(MB5.volume_for(3600, 2000), Some(400));
    assert_eq!(VB4.volume_for(3600, 1650), Some(500));
    assert_eq!(MEB1.volume_for(3600, 470), None);
}

#[test]
fn smartmi_skips_manual_everywhere() {
    let mut ctl = Controller::for_profile(initial(Mode::Sleep), &ZA1).unwrap();
    assert!(Controller::for_profile(initial(Mode::Manual), &ZA1).is_none());
    assert_eq!(ctl.apply(Request::SetFanLevel(1)), Err(Reject::OutOfRange));
    assert_eq!(
        ctl.apply(Request::SetMode(Mode::Manual)),
        Err(Reject::OutOfRange)
    );
    assert_eq!(
        ctl.set_if_gen(0, Some(false), Some(Mode::Manual)),
        Err(CurveReject::Unsupported)
    );
    assert_eq!(ctl.mode_gen(), 0);
    for mode in [Mode::Favorite, Mode::Auto, Mode::Sleep] {
        let action = next_mode_for(&ctl);
        assert_eq!(action, action_for(Key::Touch, Press::Short, &ctl));
        for req in action.requests() {
            ctl.apply(req).unwrap();
        }
        assert_eq!(ctl.settings().mode, mode);
    }
    ctl.apply(Request::SetChildLock(true)).unwrap();
    assert!(
        action_for(Key::Touch, Press::Short, &ctl)
            .requests()
            .next()
            .is_none()
    );
}

#[test]
fn nominal_speeds_do_not_round_trip_through_integer_hz() {
    let mut elite = Controller::for_profile(initial(Mode::Auto), &MEB1).unwrap();
    assert_eq!(demand(&mut elite, 0, 20, Some(8)), 470);
    assert_eq!(demand(&mut elite, 5000, 20, Some(39)), 470);
    assert_eq!(demand(&mut elite, 5001, 20, Some(39)), 1400);
    assert_eq!(demand(&mut elite, 6000, 20, Some(8)), 1400);
    assert_eq!(demand(&mut elite, 10002, 20, Some(8)), 470);
    // The other band has to last, however long the last change is ago.
    assert_eq!(demand(&mut elite, 14000, 20, Some(8)), 470);
    assert_eq!(demand(&mut elite, 19000, 20, Some(39)), 470);
    assert_eq!(
        elite.demand_rpm(19003, AirSample::default()).unwrap().get(),
        470
    );
    assert_eq!(Rpm::new(390).unwrap().legacy_hz(), 97);
    assert_eq!(Rpm::new(470).unwrap().get(), 470);
    assert_eq!(Rpm::new(0), None);
}

#[test]
fn paired_bands_and_single_input_are_distinct() {
    for p in [&VB4, &MEB1] {
        for (a, pm) in [20, 35, 55, 100, 149, 151].into_iter().enumerate() {
            for (b, coarse) in [8, 16, 24, 32, 41, 42].into_iter().enumerate() {
                let mut ctl = Controller::for_profile(initial(Mode::Auto), p).unwrap();
                assert_eq!(demand(&mut ctl, 0, pm, Some(coarse)), p.auto_rpm[a.max(b)]);
            }
        }
        assert_eq!(
            p.band(AirSample {
                pm25: None,
                coarse: Some(101)
            }),
            None
        );
        assert_eq!(
            p.band(AirSample {
                pm25: None,
                coarse: Some(39)
            }),
            Some(4)
        );
    }
    let mut ctl = Controller::for_profile(initial(Mode::Auto), &ZA1).unwrap();
    for pm in 0..=255 {
        let i = [20, 35, 40, 55, 150].partition_point(|v| *v < pm);
        assert_eq!(demand(&mut ctl, 0, pm, Some(100)), ZA1.auto_rpm[i]);
    }
}

/// PM2.5 before and after, with the step before and after on the original. At 17 to 20
/// the original keeps any step. Ours goes to the second one, and stays there.
#[test]
fn the_4_ends_a_change_one_step_early_near_a_limit() {
    for (from, old, to) in [
        (8, 0, [0, 0, 0, 0, 1, 2, 1, 2, 3, 2, 3, 4, 3, 4, 5]),
        (45, 2, [0, 2, 2, 2, 2, 2, 2, 2, 3, 2, 3, 4, 3, 4, 5]),
        (80, 3, [0, 3, 2, 2, 3, 2, 3, 3, 3, 3, 3, 4, 3, 4, 5]),
        (130, 4, [0, 4, 2, 2, 3, 2, 3, 4, 3, 4, 4, 4, 4, 4, 5]),
        (300, 5, [0, 5, 2, 2, 3, 2, 3, 4, 3, 4, 5, 4, 5, 5, 5]),
    ] {
        let air = [
            16, 17, 21, 35, 36, 43, 48, 56, 63, 93, 101, 108, 143, 150, 158,
        ];
        for (pm, original) in air.into_iter().zip(to) {
            let new = if pm == 17 { original.min(1) } else { original };
            let mut ctl = Controller::for_profile(initial(Mode::Auto), &MB5).unwrap();
            assert_eq!(demand(&mut ctl, 0, from, None), MB5.auto_rpm[old]);
            // It looks again after ten seconds.
            assert_eq!(demand(&mut ctl, 9999, pm, None), MB5.auto_rpm[old]);
            let rpm = demand(&mut ctl, 10_000, pm, None);
            assert_eq!(rpm, MB5.auto_rpm[new], "{from} to {pm}");
        }
    }
    // Between 17 and 20 the fan does not hunt: up from the lowest step only above, and
    // down from the second only below.
    for (from, step) in [(8, 0), (40, 1)] {
        let mut ctl = Controller::for_profile(initial(Mode::Auto), &MB5).unwrap();
        for (now, pm) in [(0, from), (20_000, 17), (40_000, 20), (60_000, 18)] {
            assert_eq!(demand(&mut ctl, now, pm, None), MB5.auto_rpm[step]);
        }
    }
    // One step short of its band it looks at each reading.
    let mut ctl = Controller::for_profile(initial(Mode::Auto), &MB5).unwrap();
    assert_eq!(demand(&mut ctl, 20_000, 40, None), 900);
    assert_eq!(demand(&mut ctl, 20_100, 80, None), 1250);
    assert_eq!(demand(&mut ctl, 20_200, 8, None), 1250);
}

#[test]
fn both_of_xiaomi_4_run_the_highest_speed_from_150() {
    for (p, rpm) in [(&VB4, 1650), (&MEB1, 1400), (&ZA1, 1700)] {
        let mut ctl = Controller::for_profile(initial(Mode::Auto), p).unwrap();
        assert_eq!(demand(&mut ctl, 0, 150, None), rpm);
    }
}

#[test]
fn replacing_a_unit_table_is_atomic() {
    let mut ctl = Controller::for_profile(initial(Mode::Favorite), &MB5).unwrap();
    let mut table = MB5.speeds().unwrap();
    assert_eq!(table.favorites_mut().len(), 12);
    table.favorites_mut()[0] = 460;
    assert!(ctl.set_unit_speeds(table));
    table.favorites_mut()[0] = 5555;
    assert!(!ctl.set_unit_speeds(table));
    assert!(!ctl.set_unit_speeds(MB3.speeds().unwrap()));
    assert_eq!(demand(&mut ctl, 0, 0, None), 460);
    assert_eq!(MB5.favorite_rpm[0], 450);
    assert!(
        SpeedProfile {
            cadr: Some(&[1]),
            ..MB5
        }
        .speeds()
        .is_none()
    );
    assert!(
        SpeedProfile {
            favorite_rpm: &[0; 12],
            ..MB5
        }
        .speeds()
        .is_none()
    );
}
