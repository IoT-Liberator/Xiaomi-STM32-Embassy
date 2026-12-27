//! Speed selection, Auto timing and mode changes across purifier profiles.
use purifier_core::{
    Controller, CurveReject, Mode, Reject, Request, Settings,
    panel::next_mode_for,
    profile::{AirSample, Rpm, SpeedProfile},
};
use purifier_profiles::{MB3, MB4, MB5, MEB1, RMB1, VB4, ZA1};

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
fn every_favorite_level_has_its_speed_and_air_volume_and_none_exists_beyond() {
    for profile in [&MB3, &MEB1, &MB5, &VB4, &ZA1, &MB4, &RMB1] {
        let s = initial(Mode::Favorite);
        let mut ctl = Controller::for_profile(s, profile).unwrap();
        for (i, &rpm) in profile.favorite_rpm.iter().enumerate() {
            let index = u8::try_from(i).unwrap();
            ctl.apply(Request::SetFavoriteLevel(index)).unwrap();
            assert_eq!(u32::from(demand(&mut ctl, 0, 1, None)), rpm);
            assert_eq!(profile.favorite_index(rpm), Some(index));
            let volume = profile.volume_at(3600, u16::try_from(rpm).unwrap());
            assert_eq!(volume, profile.cadr.map_or(0, |v| v[i]));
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
        ctl.apply(Request::SetPower(false)).unwrap();
        assert_eq!(demand(&mut ctl, 0, 1, None), 0);
    }
    assert_eq!(MB5.volume_at(3600, 2000), 400);
    assert_eq!(VB4.volume_at(3600, 1650), 500);
    assert_eq!(MEB1.volume_at(3600, 470), 0);
}

#[test]
fn brightness_limits_are_preserved_on_restore_and_command() {
    for (profile, limit) in [
        (&MB3, 2),
        (&MEB1, 2),
        (&MB5, 2),
        (&VB4, 2),
        (&ZA1, 2),
        (&MB4, 8),
        (&RMB1, 2),
    ] {
        let settings = Settings {
            brightness: limit,
            ..Settings::FACTORY
        };
        let mut ctl = Controller::for_profile(settings, profile).unwrap();
        assert_eq!(ctl.settings(), settings);
        ctl.apply(Request::SetBrightness(0)).unwrap();
        ctl.apply(Request::SetBrightness(limit)).unwrap();
        assert_eq!(
            ctl.apply(Request::SetBrightness(limit + 1)),
            Err(Reject::OutOfRange)
        );
        assert_eq!(ctl.settings(), settings);
        assert!(
            Controller::for_profile(
                Settings {
                    brightness: limit + 1,
                    ..settings
                },
                profile
            )
            .is_none()
        );
    }
}

#[test]
fn profiles_without_manual_mode_skip_it_for_keys_and_reject_it_for_commands() {
    for profile in [&ZA1, &MB4, &RMB1] {
        let mut ctl = Controller::for_profile(initial(Mode::Sleep), profile).unwrap();
        assert!(Controller::for_profile(initial(Mode::Manual), profile).is_none());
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
            for req in action.requests() {
                ctl.apply(req).unwrap();
            }
            assert_eq!(ctl.settings().mode, mode);
        }
    }
}

#[test]
fn the_elite_counts_from_the_last_frame_confirming_the_current_band() {
    let mut elite = Controller::for_profile(initial(Mode::Auto), &MEB1).unwrap();
    assert_eq!(demand(&mut elite, 0, 20, Some(8)), 470);
    assert_eq!(demand(&mut elite, 5000, 20, Some(39)), 470);
    assert_eq!(demand(&mut elite, 5001, 20, Some(39)), 1400);
    // No second frame in that band. Each reversal takes just one frame.
    assert_eq!(demand(&mut elite, 6000, 20, Some(8)), 470);
    assert_eq!(demand(&mut elite, 7000, 20, Some(39)), 1400);
    // Staying in the band for one more observation restarts the hold.
    assert_eq!(demand(&mut elite, 8000, 20, Some(39)), 1400);
    assert_eq!(demand(&mut elite, 13000, 20, Some(8)), 1400);
    assert_eq!(demand(&mut elite, 13001, 20, Some(8)), 470);
    assert_eq!(demand(&mut elite, 14000, 20, Some(8)), 470);
    assert_eq!(demand(&mut elite, 19000, 20, Some(39)), 470);
    assert_eq!(
        elite.demand_rpm(19003, AirSample::default()).unwrap().get(),
        470
    );
}

#[test]
fn the_3h_crosses_the_intermediate_step_only_in_the_clear_part_of_the_next_band() {
    // Measured clocks, including the same reading approached from different speeds.
    for path in [
        [
            (6, 97),
            (42, 97),
            (43, 192),
            (6, 97),
            (68, 97),
            (82, 192),
            (83, 325),
            (20, 325),
            (10, 97),
        ],
        [
            (6, 97),
            (35, 165),
            (40, 165),
            (75, 165),
            (76, 192),
            (14, 192),
            (10, 97),
            (518, 537),
            (11, 537),
        ],
        [
            (6, 97),
            (518, 537),
            (40, 325),
            (518, 537),
            (75, 325),
            (21, 165),
            (10, 97),
            (72, 97),
            (43, 192),
        ],
    ] {
        let mut ctl = Controller::for_profile(initial(Mode::Auto), &MB3).unwrap();
        for (now, (pm, hz)) in (0..).step_by(12_500).zip(path) {
            assert_eq!(ctl.demand_hz(now, Some(pm)), hz, "PM {pm} along {path:?}");
        }
    }
}

#[test]
fn fixed_intervals_apply_in_both_directions_until_the_sample_expires() {
    for (profile, period, low, high) in [
        (&VB4, 2000, 490, 1650),
        (&ZA1, 1500, 420, 2150),
        (&MB5, 10_000, 450, 2000),
        (&MB3, 10_000, 390, 1900),
    ] {
        let mut ctl = Controller::for_profile(initial(Mode::Auto), profile).unwrap();
        assert_eq!(demand(&mut ctl, 0, 6, None), low);
        assert_eq!(demand(&mut ctl, period - 1, 170, None), low);
        assert_eq!(demand(&mut ctl, period, 170, None), high);
        assert_eq!(demand(&mut ctl, 2 * period - 1, 6, None), high);
        assert_eq!(demand(&mut ctl, 2 * period, 6, None), low);
        assert_eq!(demand(&mut ctl, 3 * period, 170, None), high);
        assert_eq!(
            ctl.demand_rpm(3 * period + 1, AirSample::default())
                .unwrap()
                .get(),
            low
        );
        assert_eq!(demand(&mut ctl, 3 * period + 2, 170, None), high);
    }
}

#[test]
fn a_speed_in_rpm_is_exact_and_in_whole_hz_rounded_down() {
    assert_eq!(Rpm::new(390).unwrap().whole_hz(), 97);
    assert_eq!(Rpm::new(470).unwrap().get(), 470);
    assert_eq!(Rpm::new(0), None);
}

#[test]
fn elite_and_4_pro_take_the_worse_of_fine_and_coarse_particles_smartmi_only_the_fine() {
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
        assert_eq!(
            demand(&mut ctl, u64::from(pm) * 1500, pm, Some(100)),
            ZA1.auto_rpm[i]
        );
    }
}

/// PM2.5 and speed before and after each change on the original.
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
            let mut ctl = Controller::for_profile(initial(Mode::Auto), &MB5).unwrap();
            assert_eq!(demand(&mut ctl, 0, from, None), MB5.auto_rpm[old]);
            // It looks again after ten seconds.
            assert_eq!(demand(&mut ctl, 9999, pm, None), MB5.auto_rpm[old]);
            let rpm = demand(&mut ctl, 10_000, pm, None);
            assert_eq!(rpm, MB5.auto_rpm[original], "{from} to {pm}");
        }
    }
    // The entire range retains the previous step, even after a drop from the top.
    for (from, step) in [(8, 0), (40, 1), (45, 2), (63, 3), (108, 4), (158, 5)] {
        let mut ctl = Controller::for_profile(initial(Mode::Auto), &MB5).unwrap();
        for (now, pm) in [
            (0, from),
            (20_000, 17),
            (40_000, 20),
            (60_000, 18),
            (80_000, 19),
        ] {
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
fn only_the_4_pro_runs_its_top_speed_at_exactly_150() {
    for (p, rpm) in [(&VB4, 1650), (&MB5, 1500), (&MEB1, 1400), (&ZA1, 1700)] {
        let mut ctl = Controller::for_profile(initial(Mode::Auto), p).unwrap();
        assert_eq!(demand(&mut ctl, 0, 150, None), rpm);
    }
}

#[test]
fn a_profile_with_a_table_of_another_length_or_without_speed_is_refused() {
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
