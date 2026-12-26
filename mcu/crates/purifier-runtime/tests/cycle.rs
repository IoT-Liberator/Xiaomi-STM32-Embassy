//! Replay ordering at the link task boundary.
use link_service::{HostLink, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Instant, MotorParams, Request, SpeedTable};
use purifier_runtime::{Cycle, Inputs};

fn setup() -> (Cycle, Controller, HostLink) {
    let motor = MotorParams::new(purifier_boards::motor_params()).unwrap();
    let ctl = Controller::new(
        purifier_core::Settings {
            power: true,
            ..purifier_boards::boot_settings()
        },
        SpeedTable::new(purifier_boards::speed_table(), motor),
    );
    (
        Cycle::new(
            0,
            purifier_boards::PM_STALE_MS,
            purifier_boards::TH_STALE_MS,
        ),
        ctl,
        HostLink::new(Identity::default(), 0, purifier_profiles::Model::Mb3),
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
    use purifier_core::{Mode, profile::Rpm};
    use purifier_profiles::wire::{MB5, MEB1, VB4, ZA1};
    use purifier_sensors::pm::CoarseIndex;
    for (product, sleep) in [(&MEB1, 470), (&MB5, 450), (&VB4, 490), (&ZA1, 420)] {
        let mut initial = purifier_boards::boot_settings();
        initial.mode = Mode::Sleep;
        initial.power = true;
        let mut link = HostLink::new(Identity::default(), 0, product.model);
        let mut ctl = Controller::for_profile(initial, product.speeds).unwrap();
        let mut cycle = Cycle::new(
            0,
            purifier_boards::PM_STALE_MS,
            purifier_boards::TH_STALE_MS,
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
    use purifier_core::{
        Mode,
        fan::{Divider, TimerCodec},
        profile::Rpm,
    };
    for (mode, levels) in [
        (Mode::Manual, 3),
        (Mode::Favorite, 15),
        (Mode::Sleep, 1),
        (Mode::Auto, 1),
    ] {
        for level in 0..levels {
            let (mut cycle, mut calibrated, mut link) = setup();
            let mut profile =
                Controller::for_profile(calibrated.settings(), &purifier_profiles::MB3).unwrap();
            for ctl in [&mut calibrated, &mut profile] {
                ctl.apply(Request::SetMode(mode)).unwrap();
                if mode == Mode::Manual {
                    ctl.apply(Request::SetFanLevel(level + 1)).unwrap();
                } else if mode == Mode::Favorite {
                    ctl.apply(Request::SetFavoriteLevel(level)).unwrap();
                }
            }
            for (step, pm) in [0, 21, 43, 83, 123, 158, 258].into_iter().enumerate() {
                let now = step as u64 * 10_000;
                let mut input = ready(now);
                input.pm = Some((now, pm));
                let out = cycle.step(input, None, &mut calibrated, &mut link);
                let reference = profile.demand_rpm(now, out.air);
                assert_eq!(out.rpm.map(Rpm::whole_hz), reference.map(Rpm::whole_hz));
                let expected = match mode {
                    Mode::Manual => [192, 400, 475][usize::from(level)],
                    Mode::Favorite => [
                        97, 165, 192, 300, 312, 325, 340, 352, 377, 390, 400, 425, 475, 495, 537,
                    ][usize::from(level)],
                    Mode::Sleep => 97,
                    Mode::Auto => [97, 165, 192, 325, 400, 475, 537][step],
                };
                assert_eq!(out.rpm.map(Rpm::whole_hz), Some(expected));
                // The board applies this codec after supervision. Check the actual
                // TIM5 period and compare, including rounding at the low Auto step.
                let hz = u32::from(expected);
                let ticks = (56_000_000 + hz / 2) / hz;
                assert_eq!(
                    purifier_profiles::motor::MB3
                        .codec
                        .divider(out.rpm.unwrap()),
                    Some(Divider {
                        psc: 0,
                        arr: ticks - 1,
                        ccr: ticks / 2
                    })
                );
            }
        }
    }
}

#[test]
fn restored_fault_blocks_the_3h_motor_until_local_acknowledgement() {
    use purifier_core::{
        Door, Drive, Inputs as MotorInputs, StallState,
        motor::{RpmSupervisor, Safety},
        profile::Rpm,
    };
    let mut supervisor =
        RpmSupervisor::from_clock(MotorParams::new(purifier_boards::motor_params()).ok());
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
fn the_elite_needs_a_new_particle_frame_to_confirm_an_auto_step() {
    use purifier_core::{Mode, profile::Rpm};
    use purifier_profiles::wire::MEB1;

    let mut ctl = Controller::for_profile(
        purifier_core::Settings {
            power: true,
            mode: Mode::Auto,
            ..purifier_boards::boot_settings()
        },
        MEB1.speeds,
    )
    .unwrap();
    let mut link = HostLink::new(Identity::default(), 0, MEB1.model);
    let mut cycle = Cycle::new(
        0,
        purifier_boards::PM_STALE_MS,
        purifier_boards::TH_STALE_MS,
    );
    for now in 0..=15000 {
        let mut input = ready(now);
        // Link and supervisor wakeups between frames must not confirm a band.
        if now % 1000 == 0 {
            let pm = match now {
                0 | 7000 | 10000.. => 6,
                _ => 170,
            };
            input.pm = Some((now, pm));
        } else if (6000..7000).contains(&now) {
            // While the sensor wakes, its previous value still feeds the display.
            input.pm = Some((now, 170));
            input.pm_held = true;
        }
        let expected = match now {
            6000..7000 | 8000..15000 => 1700,
            _ => 470,
        };
        let actual = cycle
            .step(input, None, &mut ctl, &mut link)
            .rpm
            .map(Rpm::get);
        assert_eq!(actual, Some(expected), "at {now} ms");
    }
}
