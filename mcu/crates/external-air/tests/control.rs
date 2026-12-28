//! Control requests have local calibration and local provenance even when
//! two purifiers consume each other's observations.
use external_air::{Channel::*, Error, Observation, Policy, Sources, Value::Valid, Winner};
use purifier_core::{
    Controller, CurveSet, Settings,
    curve::CurveParams,
    demand_ramp::{Active, Inputs, Layer},
    profile::{AirSample, SpeedProfile},
};
use purifier_profiles::{MB3, MB4, MB5, MEB1, RMB1, VB4, ZA1};

fn setup(profile: &'static SpeedProfile) -> (Controller, Sources) {
    let ctl = Controller::for_profile(
        Settings {
            power: true,
            ..Settings::FACTORY
        },
        profile,
    )
    .unwrap();
    let mut sources = Sources::new();
    sources.set_enabled(true);
    sources.register(1, "ALPSTUGA", 0x31).unwrap();
    sources.register(2, "4 Pro", 0x3f).unwrap();
    (ctl, sources)
}

fn step(ctl: &Controller, sources: &mut Sources, now_ms: u64) -> Inputs {
    let local = sources.reading(0, Pm25, now_ms).valid().map(|n| n as u16);
    let coarse = sources.reading(0, Coarse, now_ms).valid().map(|n| n as u16);
    let mut inputs = Inputs {
        now_ms,
        inhibit: false,
        off: false,
        update_hold: false,
        set: Some(CurveSet::Auto),
        params: CurveParams::AUTO_DEFAULT,
        active: Some(Active {
            x: ctl.anchor_x(),
            y: ctl.curve_anchors(CurveSet::Auto).unwrap(),
        }),
        pm25_x10: local.map(|v| v.saturating_mul(10)),
        fixed: 0,
        floor: ctl.coarse_floor(AirSample {
            pm25: local,
            coarse,
        }) / ctl.rpm_per_curve_unit(),
    };
    sources.apply(&mut inputs, ctl);
    inputs
}

fn read(s: &mut Sources, now: u64, id: u16, seq: u16, ttl: u32, pollutants: [Option<i32>; 4]) {
    let mut values = [None; 6];
    for (field, raw) in values.iter_mut().zip(pollutants) {
        *field = raw.map(Valid);
    }
    s.observe(
        now,
        Observation {
            id,
            seq,
            age_ms: 4,
            remaining_ms: ttl,
            values,
        },
    )
    .unwrap();
}

#[test]
fn the_large_digits_and_auto_floor_can_have_different_producers_on_all_profiles() {
    // Both 3C revisions use the MB4 speed table. Exercise the common
    // calculation without binding it to an unsupported transport.
    for profile in [&MB3, &MEB1, &MB5, &VB4, &ZA1, &MB4, &RMB1] {
        let (ctl, mut s) = setup(profile);
        s.local(Pm25, Some(12), 0, 5000);
        read(&mut s, 0, 1, 1, 3000, [Some(34), None, None, None]);
        read(&mut s, 0, 2, 1, 1000, [Some(20), None, Some(80), None]);
        let active = step(&ctl, &mut s, 0);
        assert_eq!(s.effective(Pm25, 0), Some(Winner { id: 1, value: 34 }));
        assert_eq!(s.effective(Coarse, 0), Some(Winner { id: 2, value: 39 }));
        assert_eq!(s.reading(0, Pm25, 0).valid(), Some(12));
        assert_eq!(s.reading(0, Coarse, 0).valid(), None);
        assert_eq!(active.pm25_x10, Some(340));
        let demand = s.dominant().unwrap();
        assert_eq!((demand.id, demand.channel), (2, Coarse));
        assert_eq!(active.floor, ctl.anchor_y().unwrap()[4]);
        let mut layer = Layer::new();
        let initial = layer.step(&active);
        assert_eq!(demand.rpm, initial.curve_target * ctl.rpm_per_curve_unit());
        assert!(initial.ramp_cmd < initial.curve_target);
        assert_eq!(s.dominant_at(999), Some(demand));
        assert_eq!(s.dominant_at(1000), None);
        let fine = step(&ctl, &mut s, 1000);
        assert_eq!(fine.floor, 0);
        assert_eq!(fine.pm25_x10, Some(340));
        assert_eq!(s.dominant().unwrap().id, 1);
        assert_eq!(s.dominant().unwrap().channel, Pm25);
        assert_eq!(s.dominant_at(2999), s.dominant());
        assert_eq!(s.dominant_at(3000), None);
        let local = step(&ctl, &mut s, 3000);
        assert_eq!(local.pm25_x10, Some(120));
        assert_eq!(s.dominant().unwrap().id, 0);
        assert_eq!(step(&ctl, &mut s, 5000).pm25_x10, None);
        assert!(s.dominant().is_none());
    }
}

#[test]
fn two_consumers_share_only_local_observations_and_ramp_on_different_motors() {
    let (a, mut three) = setup(&MB3);
    let (b, mut four) = setup(&VB4);
    three.local(Pm25, Some(12), 0, 5000);
    four.local(Pm25, Some(20), 0, 5000);
    four.register(2, "3H", 1).unwrap();
    for s in [&mut three, &mut four] {
        read(s, 0, 1, 0, 1000, [Some(34), None, None, None]);
    }
    for tick in 0..=2 {
        let now = u64::from(tick) * 500;
        let left = three.reading(0, Pm25, now).valid();
        let right = four.reading(0, Pm25, now).valid();
        read(&mut three, now, 2, tick, 1000, [right, None, None, None]);
        read(&mut four, now, 2, tick, 1000, [left, None, None, None]);
        let x = step(&a, &mut three, now);
        let y = step(&b, &mut four, now);
        let expected = if now < 1000 { 340 } else { 200 };
        assert_eq!(x.pm25_x10, Some(expected));
        assert_eq!(y.pm25_x10, Some(expected));
        assert_ne!(three.dominant().unwrap().rpm, four.dominant().unwrap().rpm);
        assert_eq!((left, right), (Some(12), Some(20)));
    }
    assert_eq!(three.dominant().unwrap().id, 2);
    assert_eq!(four.dominant().unwrap().id, 0);
    assert_eq!(step(&a, &mut three, 2000).pm25_x10, Some(120));
}

#[test]
fn distinct_channel_curves_are_explicit_and_never_receive_an_index_or_climate() {
    let (ctl, mut s) = setup(&MEB1);
    // Synthetic thresholds only, deliberately unrelated to display bands.
    let synthetic = Policy {
        anchors: [0, 1, 2, 3, 4, 5],
    };
    for ch in [Pm25, Coarse, Temperature, Humidity] {
        assert_eq!(s.set_policy(ch, Some(synthetic)), Err(Error::Channel));
    }
    for anchors in [
        [0, 1, 1, 2, 3, 4],
        [0, 2, 3, 4, 5, 65535],
        [5, 6, 7, 8, 9, 10],
    ] {
        assert_eq!(
            s.set_policy(Tvoc, Some(Policy { anchors })),
            Err(Error::Range)
        );
    }
    for ch in [Pm1, Pm10, Tvoc] {
        s.local(Pm25, Some(5), 0, 1000);
        let mut values = [None; 4];
        values[ch as usize] = Some(5);
        read(&mut s, 0, 2, 1, 500, values);
        let idle = step(&ctl, &mut s, 0);
        assert_eq!(idle.floor, 0);
        assert_eq!(s.dominant().unwrap().id, 0);
        s.set_policy(ch, Some(synthetic)).unwrap();
        let raised = step(&ctl, &mut s, 1);
        assert_eq!(raised.floor, 1700);
        let dominant = s.dominant().unwrap();
        assert_eq!((dominant.id, dominant.channel), (2, ch));
        assert_eq!(dominant.rpm, 1700);
        assert_eq!(dominant.ceiling_rpm, 1700);
        let mut capped = idle;
        capped.params.cap = 1;
        s.apply(&mut capped, &ctl);
        assert_eq!(s.dominant().unwrap().rpm, 900);
        assert_eq!(Layer::new().step(&capped).curve_target, 900);
        assert_eq!(step(&ctl, &mut s, 500).floor, 0);
        s.set_policy(ch, None).unwrap();
    }
}

#[test]
fn local_index_stays_distinct_from_remote_mass_and_wins_if_larger() {
    let (ctl, mut s) = setup(&MEB1);
    s.local(Pm25, Some(20), 0, 5000);
    s.local(Coarse, Some(8), 0, 5000);
    assert_eq!(step(&ctl, &mut s, 0).floor, 470);
    assert_eq!(s.dominant().unwrap().channel, Pm25);
    read(&mut s, 1, 2, 1, 2000, [Some(20), None, Some(80), None]);
    assert_eq!(step(&ctl, &mut s, 1).floor, 1400);
    assert_eq!(s.dominant().unwrap().id, 2);
    s.local(Coarse, Some(100), 2, 5000);
    assert_eq!(step(&ctl, &mut s, 2).floor, 1700);
    assert_eq!(s.dominant().unwrap().id, 0);
    assert_eq!(s.reading(0, Pm10, 2).valid(), None);
    assert_eq!(s.effective(Pm10, 2).unwrap().value, 80);
    s.local(Coarse, None, 3, 5000);
    assert_eq!(step(&ctl, &mut s, 3).floor, 1400);
    s.remove(2);
    assert_eq!(step(&ctl, &mut s, 4).floor, 0);
}

#[test]
fn mode_power_update_and_motor_guards_precede_cooperation() {
    let (ctl, mut s) = setup(&MEB1);
    let local = step(&ctl, &mut s, 0);
    read(&mut s, 1, 2, 0, 2000, [Some(400), None, Some(855), None]);
    for mut blocked in [
        Inputs {
            set: None,
            fixed: 800,
            ..local
        },
        Inputs {
            set: Some(CurveSet::Sleep),
            ..local
        },
        Inputs { off: true, ..local },
        Inputs {
            update_hold: true,
            ..local
        },
        Inputs {
            inhibit: true,
            ..local
        },
        Inputs {
            active: None,
            ..local
        },
    ] {
        let expected = blocked;
        s.apply(&mut blocked, &ctl);
        assert_eq!(blocked, expected);
        assert_eq!(s.dominant(), None);
    }
    s.set_enabled(false);
    assert_eq!(step(&ctl, &mut s, 1).floor, 0);
    assert_eq!(s.dominant(), None);
    s.set_enabled(true);
    assert_eq!(step(&ctl, &mut s, 1).floor, 1700);
    s.clear_external();
    assert_eq!(s.dominant(), None);
}

#[test]
fn equal_readings_preserve_the_valid_incumbent() {
    let (ctl, mut s) = setup(&MEB1);
    s.local(Pm25, Some(12), 0, 5000);
    read(&mut s, 1, 2, 2, 50, [Some(20), None, None, None]);
    step(&ctl, &mut s, 1);
    read(&mut s, 2, 1, 3, 100, [Some(20), None, None, None]);
    step(&ctl, &mut s, 2);
    assert_eq!(s.dominant().unwrap().id, 2);
    step(&ctl, &mut s, 51);
    assert_eq!(s.dominant().unwrap().id, 1);
    step(&ctl, &mut s, 102);
    assert_eq!(s.dominant().unwrap().id, 0);
}

#[test]
fn equal_motor_requests_do_not_transfer_control_to_the_larger_number() {
    let (ctl, mut s) = setup(&MEB1);
    s.local(Pm25, Some(150), 0, 1000);
    step(&ctl, &mut s, 0);
    read(&mut s, 1, 1, 0, 100, [Some(200), None, None, None]);
    step(&ctl, &mut s, 1);
    assert_eq!(s.effective(Pm25, 1).unwrap().id, 1);
    assert_eq!(
        s.dominant().unwrap().id,
        0,
        "both readings hit the same speed cap"
    );
    s.local(Pm25, Some(12), 2, 1000);
    step(&ctl, &mut s, 2);
    assert_eq!(s.dominant().unwrap().id, 1);
    read(&mut s, 3, 2, 1, 100, [Some(300), None, None, None]);
    step(&ctl, &mut s, 3);
    assert_eq!(s.effective(Pm25, 3).unwrap().id, 2);
    assert_eq!(s.dominant().unwrap().id, 1, "equal capped RPM");
    step(&ctl, &mut s, 101);
    assert_eq!(s.dominant().unwrap().id, 2);
    step(&ctl, &mut s, 103);
    assert_eq!(s.dominant().unwrap().id, 0);
}

#[test]
fn equal_coarse_bands_keep_the_dominant_source_independently_of_the_maximum() {
    let (ctl, mut s) = setup(&MEB1);
    s.local(Pm25, Some(12), 0, 1000);
    s.local(Coarse, Some(36), 0, 1000);
    step(&ctl, &mut s, 0);
    read(&mut s, 1, 2, 1, 100, [Some(20), None, Some(80), None]);
    step(&ctl, &mut s, 1);
    assert_eq!(s.effective(Coarse, 1).unwrap().id, 2);
    assert_eq!(s.dominant().unwrap().id, 0);
}
