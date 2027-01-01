//! Control requests have local calibration and local provenance even when
//! two purifiers consume each other's observations.
use external_air::{Channel::*, Observation, Sources, Value::Valid, Winner};
use purifier_core::{
    Controller, CurveSet, Settings,
    curve::CurveParams,
    demand_ramp::{Active, Inputs, Layer},
    profile::{AirSample, SpeedProfile},
};
use purifier_profiles::catalogue;

fn setup(profile: &'static SpeedProfile) -> (Controller, Sources) {
    let ctl = Controller::for_profile(
        Settings {
            power: true,
            ..Settings::FACTORY
        },
        profile,
        purifier_core::BRIGHTNESS_MAX,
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
        params: ctl.curve(CurveSet::Auto).params,
        active: Some(Active {
            response: ctl.response(CurveSet::Auto),
            x: ctl.anchor_x(),
            y: ctl.curve_anchors(CurveSet::Auto).unwrap(),
        }),
        pm25_x10: local.map(|v| v.saturating_mul(10)),
        fixed: 0,
        floor: ctl.coarse_floor(AirSample {
            pm25: local,
            coarse,
        }),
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
fn external_pm_and_coarse_preserve_the_receivers_nominal_rpm() {
    let (ctl, mut sources) = setup(catalogue::mb3::PRODUCT.motor);
    read(&mut sources, 0, 1, 1, 3000, [Some(15), None, None, None]);
    let first = step(&ctl, &mut sources, 0);
    let mut ramp = Layer::new();
    let initial = ramp.step(&first);
    assert_eq!((initial.curve_target, initial.ramp_cmd), (851, 390));
    assert_eq!(sources.dominant().unwrap().rpm, 851);
    read(
        &mut sources,
        100,
        2,
        1,
        1000,
        [Some(20), None, Some(80), None],
    );
    let next = step(&ctl, &mut sources, 100);
    let winner = sources.dominant().unwrap();
    assert_eq!((winner.id, winner.channel, winner.rpm), (2, Coarse, 1721));
    assert_eq!(ramp.step(&next).curve_target, 1721);
}

#[test]
fn the_large_digits_and_auto_floor_can_have_different_producers_on_all_profiles() {
    for target in purifier_profiles::Target::all() {
        let profile = target.product().motor;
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
        assert_eq!(demand.rpm, initial.curve_target);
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
    let (a, mut three) = setup(catalogue::mb3::PRODUCT.motor);
    let (b, mut four) = setup(catalogue::vb4::PRODUCT.motor);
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
fn telemetry_only_channels_cannot_request_speed() {
    for ch in [Pm1, Pm10] {
        let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
        s.local(Pm25, Some(5), 0, 1000);
        let mut values = [None; 4];
        values[ch as usize] = Some(65535);
        read(&mut s, 0, 2, 1, 500, values);
        assert_eq!(step(&ctl, &mut s, 0).floor, 0);
        assert_eq!(s.dominant().unwrap().id, 0);
        assert_eq!(s.effective(ch, 0).unwrap().value, 65535);
    }
}

#[test]
fn voc_thresholds_are_continuous_capped_and_independent_of_rfid_and_radio() {
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
    for (seq, (index, ppb, rpm)) in [
        (0, 0, 0),
        (150, 250, 0),
        (175, 375, 685),
        (200, 500, 900),
        (250, 750, 1150),
        (300, 1000, 1250),
        (350, 1500, 1400),
        (400, 2000, 1700),
        (500, 65535, 1700),
    ]
    .into_iter()
    .enumerate()
    {
        s.set_enabled(false);
        s.local_gas(Some(index), None, 0);
        let offline = step(&ctl, &mut s, 0);
        assert_eq!(offline.floor, rpm);
        if rpm != 0 {
            assert!(s.dominant().unwrap().from_index);
        }
        s.local_gas(None, Some(ppb), 0);
        assert_eq!(step(&ctl, &mut s, 0).floor, rpm);
        s.local_gas(None, None, 0);
        read(
            &mut s,
            0,
            2,
            seq as u16,
            500,
            [None, None, None, Some(ppb.into())],
        );
        assert_eq!(step(&ctl, &mut s, 0).floor, 0);
        s.set_enabled(true);
        assert_eq!(step(&ctl, &mut s, 0).floor, rpm);
        if rpm != 0 {
            assert_eq!(s.dominant().unwrap().id, 2);
        }
        s.set_gas_filter(false);
        assert_eq!(step(&ctl, &mut s, 0).floor, 0);
        assert_eq!(s.effective(Tvoc, 0).unwrap().value, i32::from(ppb));
        s.set_gas_filter(true);
    }
    let mut capped = step(&ctl, &mut s, 0);
    capped.floor = 0;
    capped.params.cap = 1;
    s.apply(&mut capped, &ctl);
    assert_eq!(s.dominant().unwrap().rpm, 900);
    assert_eq!(Layer::new().step(&capped).curve_target, 900);
    assert_eq!(step(&ctl, &mut s, 500).floor, 0);
}

#[test]
fn ppb_and_index_compete_as_demands_and_estimates_never_feed_back() {
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
    s.local_gas(Some(350), Some(0), 100);
    assert_eq!(s.native_ppb(100), Some(0));
    assert_eq!(s.estimated_ppb(100), None);
    read(&mut s, 100, 2, 1, 1000, [None, None, None, Some(500)]);
    assert_eq!(step(&ctl, &mut s, 100).floor, 1400);
    assert!(s.dominant().unwrap().from_index);
    assert_eq!(s.effective(Tvoc, 100).unwrap().value, 500);
    s.local_gas(Some(175), None, 101);
    assert_eq!(s.estimated_ppb(101), Some(375));
    assert_eq!(step(&ctl, &mut s, 101).floor, 900);
    assert_eq!(s.dominant().unwrap().id, 2);
    s.clear_external();
    assert_eq!(step(&ctl, &mut s, 102).floor, 685);
    assert_eq!(s.effective(Tvoc, 102), None);
    assert_eq!(s.dominant_at(5101), None);
    assert_eq!(s.estimated_ppb(5101), None);
    assert_eq!(step(&ctl, &mut s, 5101).floor, 0);
    for (value, expected) in [
        (0, 0),
        (75, 125),
        (150, 250),
        (350, 1500),
        (400, 2000),
        (500, 2000),
    ] {
        s.local_gas(Some(value), None, 5102);
        assert_eq!(s.estimated_ppb(5102), Some(expected));
    }
}

#[test]
fn local_index_stays_distinct_from_remote_mass_and_wins_if_larger() {
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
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
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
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
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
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
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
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
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
    s.local(Pm25, Some(12), 0, 1000);
    s.local(Coarse, Some(36), 0, 1000);
    step(&ctl, &mut s, 0);
    read(&mut s, 1, 2, 1, 100, [Some(20), None, Some(80), None]);
    step(&ctl, &mut s, 1);
    assert_eq!(s.effective(Coarse, 1).unwrap().id, 2);
    assert_eq!(s.dominant().unwrap().id, 0);
}

#[test]
fn losing_the_radio_when_local_gas_expires_retires_even_a_small_floor() {
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
    s.local(Pm25, Some(0), 0, 10000);
    s.local_gas(None, Some(255), 0);
    let initial = step(&ctl, &mut s, 0);
    assert_eq!(initial.floor, 479);
    let mut layer = Layer::new();
    assert_eq!(layer.step(&initial).curve_target, 479);
    s.clear_external();
    let mut next = Inputs {
        now_ms: 5000,
        floor: 0,
        ..initial
    };
    let retired = s.apply(&mut next, &ctl);
    assert_eq!(
        layer.step_with_source_change(&next, retired).curve_target,
        470
    );
}

#[test]
fn equal_requests_prefer_the_incumbent_then_local_then_slot_order() {
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
    s.local_gas(Some(200), None, 0);
    read(&mut s, 0, 2, 1, 1000, [None, None, None, Some(500)]);
    read(&mut s, 0, 1, 1, 1000, [Some(20), None, None, None]);
    step(&ctl, &mut s, 0);
    assert!(s.dominant().unwrap().from_index);
    s.local_gas(None, None, 1);
    step(&ctl, &mut s, 1);
    assert_eq!(s.dominant().unwrap().id, 1);
    s.local_gas(Some(200), None, 2);
    step(&ctl, &mut s, 2);
    assert_eq!(s.dominant().unwrap().id, 1);
    let (ctl, mut s) = setup(catalogue::meb1::PRODUCT.motor);
    read(&mut s, 0, 2, 1, 1000, [Some(300), None, None, None]);
    read(&mut s, 0, 1, 1, 1000, [Some(150), None, None, None]);
    step(&ctl, &mut s, 0);
    assert_eq!(s.effective(Pm25, 0).unwrap().id, 2);
    assert_eq!(s.dominant().unwrap().id, 1);
}

#[test]
fn carbon_affects_gas_demand_only_and_survives_radio_session_loss() {
    let (ctl, mut sources) = setup(catalogue::za1::PRODUCT.motor);
    sources.local_gas(Some(400), Some(2000), 0);
    assert!(sources.has_activated_carbon());
    assert!(step(&ctl, &mut sources, 0).floor > 0);
    sources.set_gas_filter(false);
    sources.clear_external();
    assert!(!sources.has_activated_carbon());
    assert_eq!(step(&ctl, &mut sources, 1).floor, 0);
    assert_eq!(sources.index(1), Some(400));
    assert_eq!(sources.native_ppb(1), Some(2000));
    sources.reset();
    assert!(sources.has_activated_carbon());
    assert_eq!(sources.native_ppb(2), None);
}

#[test]
fn custom_projects_the_winning_measurement_once_and_leaves_sleep_anchored() {
    use purifier_core::curve::Response;
    let (mut ctl, mut sources) = setup(catalogue::meb1::PRODUCT.motor);
    let params = CurveParams::AUTO_DEFAULT;
    ctl.set_custom_auto(8, params).unwrap();
    assert_eq!(ctl.response(CurveSet::Sleep), Response::Anchored);
    read(&mut sources, 0, 1, 1, 500, [Some(35), None, None, None]);
    let demand = step(&ctl, &mut sources, 0);
    assert_eq!(sources.dominant().unwrap().rpm, 1040);
    let mut ramp = Layer::new();
    assert_eq!(ramp.step(&demand).curve_target, 1040);
    assert!(ctl.set_custom_auto(0, params).is_err());
    assert_eq!(ctl.curve(CurveSet::Auto).rev, 8);
    assert_eq!(ctl.response(CurveSet::Auto), Response::Bezier);
    ctl.set_curve(CurveSet::Auto, 9, params).unwrap();
    let demand = step(&ctl, &mut sources, 1);
    assert_eq!(sources.dominant().unwrap().rpm, 1150);
    assert_eq!(ramp.step(&demand).curve_target, 1150);
}
