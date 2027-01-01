//! Replay ordering at the link task boundary.
use link_service::{HostLink, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Instant, Request};
use purifier_profiles::Model;
use purifier_runtime::{BufferedInputs, Inputs};

fn setup() -> (BufferedInputs, Controller, HostLink) {
    let ctl = Controller::new(
        purifier_core::Settings {
            power: true,
            ..purifier_core::Settings::FACTORY
        },
        purifier_profiles::wire::product(Model::Mb3.expect_buffered())
            .calibrated_speeds([390, 770, 1300, 1600, 1900, 2150]),
    );
    (
        BufferedInputs::new(
            0,
            purifier_core::freshness::PM_STALE_MS,
            purifier_core::freshness::TH_STALE_MS,
        ),
        ctl,
        HostLink::new(Identity::default(), 0, Model::Mb3.expect_buffered()),
    )
}
fn ready(now_ms: u64) -> Inputs {
    Inputs {
        now_ms,
        nv_handed_over: true,
        ..Inputs::default()
    }
}

#[test]
fn a_stored_off_never_starts_the_motor() {
    let (mut cycle, mut ctl, mut link) = setup();
    assert!(ctl.settings().power);
    assert_eq!(
        cycle.step(Inputs::default(), None, &mut ctl, &mut link).rpm,
        None
    );
    ctl.apply(Request::SetPower(false)).unwrap();
    for now in [1, 100, 2000, 6000] {
        assert_eq!(cycle.step(ready(now), None, &mut ctl, &mut link).rpm, None);
    }
}

#[test]
fn traffic_on_the_link_hides_neither_a_silent_sensor_nor_a_door_pulse() {
    let (mut cycle, mut ctl, mut link) = setup();
    assert_eq!(cycle.deadline(Instant::from_millis(0), 100), 100);
    for now in 0..=5100 {
        link.on_bytes(now, b"noise\r", &mut ctl);
        let mut input = ready(now);
        if now == 100 {
            input.pm = Some((now, 95));
            input.climate = Some((now, (246, 510)));
        }
        input.supervisor.seen.door_open = now == 450;
        let output = cycle.step(input, None, &mut ctl, &mut link);
        assert_eq!(output.rpm.is_none(), now == 450);
        let fresh = (100..5100).contains(&now);
        assert_eq!(output.air.pm25, fresh.then_some(95));
        assert_eq!(output.th, fresh.then_some((246, 510)));
        assert_eq!(output.pm_fault, now == 5100);
        assert_eq!(output.th_fault, now == 5100);
    }
}

#[test]
fn direct_motor_writes_observe_power_and_mode_order_in_the_same_batch() {
    use purifier_core::profile::Rpm;

    for (batch, direct) in [
        ("10 8 1200 2 2 true", false),
        ("10 8 1200 2 5 0", false),
        ("2 2 true 10 8 1200", true),
        ("2 5 0 10 8 1200", true),
    ] {
        let (mut cycle, mut ctl, mut link) = setup();
        let mut out = [0; LINE_OUT];
        for now in 0..3 {
            link.poll_tx(now, ctl.settings(), Snapshot::default(), &mut out)
                .unwrap();
            link.on_bytes(now, b"ok\r", &mut ctl);
        }
        assert_eq!(
            link.poll_tx(3, ctl.settings(), Snapshot::default(), &mut out)
                .unwrap(),
            b"get_down\r"
        );
        let baseline = cycle.step(ready(3), None, &mut ctl, &mut link).rpm;
        assert_ne!(baseline, Rpm::new(1200));
        link.on_bytes(
            4,
            format!("down set_properties {batch}\r").as_bytes(),
            &mut ctl,
        );
        assert_eq!(ctl.mode_gen(), 1);
        let rpm = cycle.step(ready(4), None, &mut ctl, &mut link).rpm;
        assert_eq!(
            rpm,
            if direct { Rpm::new(1200) } else { baseline },
            "{batch}"
        );
    }
}

#[test]
fn an_update_request_stops_a_running_fan() {
    let (mut cycle, mut ctl, mut link) = setup();
    let mut out = [0; LINE_OUT];
    for now in 0..3 {
        link.poll_tx(now, ctl.settings(), Snapshot::default(), &mut out)
            .unwrap();
        link.on_bytes(now, b"ok\r", &mut ctl);
    }
    assert_eq!(
        link.poll_tx(3, ctl.settings(), Snapshot::default(), &mut out)
            .unwrap(),
        b"get_down\r"
    );
    assert!(
        cycle
            .step(ready(3), None, &mut ctl, &mut link)
            .rpm
            .is_some()
    );
    link.on_bytes(4, b"down update_fw\r", &mut ctl);
    assert!(link.update_hold());
    assert_eq!(cycle.step(ready(4), None, &mut ctl, &mut link).rpm, None);
}

#[test]
fn each_model_sleeps_at_its_own_speed_and_the_coarse_index_expires_alone() {
    use drv_pms::CoarseIndex;
    use purifier_core::{Mode, profile::Rpm};
    const MB5: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
    const MEB1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
    const VB4: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
    const ZA1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Za1.expect_buffered());
    for (product, sleep) in [(&MEB1, 470), (&MB5, 450), (&VB4, 490), (&ZA1, 420)] {
        let mut initial = purifier_core::Settings::FACTORY;
        initial.mode = Mode::Sleep;
        initial.power = true;
        let mut link = HostLink::new(Identity::default(), 0, product.model);
        let mut ctl =
            Controller::for_profile(initial, product.speeds, purifier_core::BRIGHTNESS_MAX)
                .unwrap();
        let mut cycle = BufferedInputs::new(
            0,
            purifier_core::freshness::PM_STALE_MS,
            purifier_core::freshness::TH_STALE_MS,
        );
        assert!(
            cycle
                .step(Inputs::default(), None, &mut ctl, &mut link)
                .rpm
                .is_none()
        );
        let index = CoarseIndex::from_raw(40);
        let request = cycle.step(ready(10), Some((10, index)), &mut ctl, &mut link);
        assert_eq!(request.rpm.map(Rpm::get), Some(sleep));
        let mut pulse = ready(100);
        pulse.supervisor.seen.door_open = true;
        pulse.pm = Some((100, 25));
        assert!(cycle.step(pulse, None, &mut ctl, &mut link).rpm.is_none());
        assert_eq!(cycle.deadline(Instant::from_millis(100), 9999), 1000);
        let out = cycle.step(ready(5010), None, &mut ctl, &mut link);
        assert_eq!(out.air.coarse, None);
        assert_eq!(out.air.pm25, Some(25));
        assert_eq!(out.rpm.map(Rpm::get), Some(sleep));
    }
}

#[test]
fn the_3h_calibration_and_profile_produce_the_same_timer_values() {
    use purifier_core::{Mode, fan::Divider, profile::Rpm};
    use purifier_runtime::CurveRun;
    let manual = [192, 400, 475]
        .into_iter()
        .enumerate()
        .map(|(level, hz)| (Mode::Manual, level as u8 + 1, 0, hz));
    let favorite = [
        97, 165, 192, 300, 312, 325, 340, 352, 377, 390, 400, 425, 475, 495, 537,
    ]
    .into_iter()
    .enumerate()
    .map(|(level, hz)| (Mode::Favorite, level as u8, 0, hz));
    let auto = [0, 15, 20, 35, 55, 100, 150]
        .into_iter()
        .zip([97, 212, 251, 340, 376, 430, 537])
        .map(|(pm, hz)| (Mode::Auto, 0, pm, hz));
    for (mode, level, pm, expected) in
        manual
            .chain(favorite)
            .chain(auto)
            .chain([(Mode::Sleep, 0, 150, 97)])
    {
        let (mut cycle, mut calibrated, mut link) = setup();
        let mut profile = Controller::for_profile(
            calibrated.settings(),
            purifier_profiles::catalogue::mb3::PRODUCT.motor,
            purifier_core::BRIGHTNESS_MAX,
        )
        .unwrap();
        let mut curve = CurveRun::new(0);
        for ctl in [&mut calibrated, &mut profile] {
            ctl.apply(Request::SetMode(mode)).unwrap();
            if mode == Mode::Manual {
                ctl.apply(Request::SetFanLevel(level)).unwrap();
            } else if mode == Mode::Favorite {
                ctl.apply(Request::SetFavoriteLevel(level)).unwrap();
            }
        }
        let mut rpm = None;
        for now in (0..=45_000).step_by(100) {
            let input = Inputs {
                pm: Some((now, pm)),
                ..ready(now)
            };
            let out = cycle.step(input, None, &mut calibrated, &mut link);
            let reference = curve.step(input, out.air, &mut profile, false).0;
            assert_eq!(out.rpm, reference, "{mode:?} PM2.5={pm} t={now}");
            rpm = out.rpm;
        }
        assert_eq!(
            rpm.map(Rpm::whole_hz),
            Some(expected),
            "{mode:?} PM2.5={pm}"
        );
        // Check the actual TIM5 period and compare, including rounding at the low Auto anchor.
        let hz = u32::from(expected);
        let ticks = (56_000_000 + hz / 2) / hz;
        assert_eq!(
            purifier_profiles::motor::MB3.codec.divider(rpm.unwrap()),
            Some(Divider {
                psc: 0,
                arr: ticks - 1,
                ccr: ticks / 2
            })
        );
    }
}

#[test]
fn restored_fault_blocks_the_3h_motor_until_local_acknowledgement() {
    use purifier_core::{
        Door, Drive, Inputs as MotorInputs, StallState, motor::Safety, profile::Rpm,
    };
    let mut supervisor =
        purifier_profiles::motor::MB3.supervisor(purifier_profiles::catalogue::mb3::PRODUCT.motor);
    supervisor.latch();
    let closed = MotorInputs {
        door: Door::Closed,
        tach_pulses: 0,
    };
    for (time, demand) in [(0, 0), (500, 2200), (1000, 0), (1500, 2200)] {
        supervisor.request_speed(Rpm::new(demand));
        let out = supervisor.decide(Instant::from_millis(time), closed);
        assert_eq!(out.drive, Drive::Stop);
        assert_eq!(out.stall, StallState::Latched);
    }
    assert!(supervisor.clear_latch());
    let out = supervisor.decide(Instant::from_millis(2000), closed);
    assert_eq!(out.drive, Drive::Run(Rpm::new(2200).unwrap()));
}

#[test]
fn auto_uses_fresh_pm_during_warmup_then_uses_the_mean_and_recovers_after_silence() {
    use purifier_core::{Mode, Settings};
    const MEB1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Meb1.expect_buffered());

    let mut ctl = Controller::for_profile(
        Settings {
            power: true,
            mode: Mode::Auto,
            ..purifier_core::Settings::FACTORY
        },
        MEB1.speeds,
        purifier_core::BRIGHTNESS_MAX,
    )
    .unwrap();
    let mut link = HostLink::new(Identity::default(), 0, MEB1.model);
    let mut cycle = BufferedInputs::new(
        0,
        purifier_core::freshness::PM_STALE_MS,
        purifier_core::freshness::TH_STALE_MS,
    );
    let reading = |now, pm| Inputs {
        pm: Some((now, pm)),
        ..ready(now)
    };

    let first = cycle.step(reading(0, 170), None, &mut ctl, &mut link);
    assert_eq!(first.curve_out.pm25_avg_x10, None);
    assert_eq!(first.curve_out.curve_target, 1700);
    assert_eq!(first.curve_out.ramp_cmd, 470);
    for now in (1000..30000).step_by(1_000) {
        let out = cycle.step(reading(now, 10), None, &mut ctl, &mut link);
        assert_eq!(out.curve_out.pm25_avg_x10, None);
        assert_eq!(out.curve_out.curve_target, 685);
    }
    let mean = cycle.step(reading(30000, 170), None, &mut ctl, &mut link);
    assert_eq!(mean.curve_out.pm25_avg_x10, Some(153));
    assert_eq!(mean.curve_out.curve_target, 799);

    let silent = cycle.step(ready(35000), None, &mut ctl, &mut link);
    assert!(silent.pm_fault);
    assert_eq!(silent.curve_out.pm25_avg_x10, None);
    assert_eq!(silent.curve_out.curve_target, 470);
    let recovered = cycle.step(reading(35100, 170), None, &mut ctl, &mut link);
    assert!(!recovered.pm_fault);
    assert!(recovered.curve_out.pm25_avg_x10.is_some());
    assert!(recovered.curve_out.curve_target > 470);

    let recovered = cycle.step(reading(96000, 170), None, &mut ctl, &mut link);
    assert_eq!(recovered.curve_out.pm25_avg_x10, None);
    assert_eq!(recovered.curve_out.curve_target, 1700);
}

#[test]
fn held_display_readings_do_not_keep_auto_above_its_silence_target() {
    let (mut cycle, mut ctl, mut link) = setup();
    let live = Inputs {
        pm: Some((0, 170)),
        ..ready(0)
    };
    assert_eq!(
        cycle
            .step(live, None, &mut ctl, &mut link)
            .curve_out
            .curve_target,
        2150
    );
    let held = Inputs {
        pm: Some((5000, 170)),
        pm_held: true,
        ..ready(5000)
    };
    let out = cycle.step(held, None, &mut ctl, &mut link);
    assert_eq!(out.air.pm25, Some(170));
    assert_eq!(out.curve_out.curve_target, 390);
    // Even a caller supplying the current time on a held report cannot
    // restart the tracker's five-second deadline.
    assert!(out.pm_fault);
    let expired = cycle.step(ready(5001), None, &mut ctl, &mut link);
    assert_eq!(expired.air.pm25, None);
    assert!(expired.pm_fault);
}

#[test]
fn a_new_fine_only_frame_drops_the_coarse_floor_immediately() {
    use drv_pms::CoarseIndex;
    use purifier_core::{Mode, Settings};
    const VB4: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Vb4.expect_buffered());

    let mut ctl = Controller::for_profile(
        Settings {
            power: true,
            mode: Mode::Auto,
            ..purifier_core::Settings::FACTORY
        },
        VB4.speeds,
        purifier_core::BRIGHTNESS_MAX,
    )
    .unwrap();
    let mut link = HostLink::new(Identity::default(), 0, VB4.model);
    let mut cycle = BufferedInputs::new(
        0,
        purifier_core::freshness::PM_STALE_MS,
        purifier_core::freshness::TH_STALE_MS,
    );
    let reading = |now, pm| Inputs {
        pm: Some((now, pm)),
        ..ready(now)
    };
    let coarse = CoarseIndex::from_raw(39);
    let first = cycle.step(reading(0, 6), Some((0, coarse)), &mut ctl, &mut link);
    assert_eq!(first.air.coarse, Some(39));
    assert_eq!(first.curve_out.curve_target, 1367);

    let mut held = reading(0, 6);
    held.now_ms = 250;
    held.pm_held = true;
    let out = cycle.step(held, None, &mut ctl, &mut link);
    assert_eq!(out.air.coarse, Some(39));
    assert_eq!(out.curve_out.curve_target, 1367);

    let out = cycle.step(reading(300, 6), None, &mut ctl, &mut link);
    assert_eq!(out.air.coarse, None);
    assert_eq!(out.curve_out.curve_target, 612);
    held.now_ms = 400;
    let out = cycle.step(held, Some((0, coarse)), &mut ctl, &mut link);
    assert_eq!(out.air.coarse, None);
}

#[test]
fn the_same_fine_measurement_has_the_same_indicator_on_every_oled_product() {
    const MB3: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
    const MB5: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Mb5.expect_buffered());
    const MEB1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
    const VB4: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Vb4.expect_buffered());
    const ZA1: purifier_profiles::wire::Product =
        *purifier_profiles::wire::product(Model::Za1.expect_buffered());

    let settings = purifier_core::Settings {
        power: true,
        ..purifier_core::Settings::FACTORY
    };
    for (pm, band, led) in [
        (0, 0, 0),
        (20, 0, 0),
        (21, 1, 0),
        (35, 1, 0),
        (36, 2, 1),
        (55, 2, 1),
        (56, 3, 1),
        (100, 3, 1),
        (101, 4, 2),
        (150, 4, 2),
        (151, 5, 2),
    ] {
        for product in [&MB3, &MEB1, &MB5, &VB4, &ZA1] {
            let mut ctl =
                Controller::for_profile(settings, product.speeds, purifier_core::BRIGHTNESS_MAX)
                    .unwrap();
            let mut cycle = BufferedInputs::new(
                0,
                purifier_core::freshness::PM_STALE_MS,
                purifier_core::freshness::TH_STALE_MS,
            );
            let mut link = HostLink::new(Identity::default(), 0, product.model);
            let mut input = ready(1);
            input.pm = Some((1, pm));
            let out = cycle.step(input, None, &mut ctl, &mut link);
            assert_eq!(out.air_band, Some(band), "{:?} at {pm}", product.model);
            assert!(!out.update_warning);
            assert_eq!(
                out.air_band.map(purifier_core::indicator::led),
                Some(led),
                "{:?} at {pm}",
                product.model
            );
        }
    }
}
