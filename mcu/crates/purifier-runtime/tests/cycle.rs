//! Replay ordering at the link task boundary.
use link_service::{Front, Identity, LINE_OUT, Snapshot};
use purifier_core::{Controller, Instant, MotorParams, Request, SpeedTable};
use purifier_runtime::{Cycle, Inputs};

fn setup() -> (Cycle, Controller, Front) {
    let motor = MotorParams::new(board_3h::motor_params().unwrap()).unwrap();
    let ctl = Controller::new(
        board_3h::boot_settings(),
        SpeedTable::new(board_3h::speed_table().unwrap(), motor),
    );
    (
        Cycle::new(
            0,
            Some(motor),
            board_3h::RPM_PER_HZ.try_into().unwrap(),
            board_3h::PM_STALE_MS,
            board_3h::TH_STALE_MS,
        ),
        ctl,
        Front::new(Identity::default(), 0),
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
fn restored_off_has_no_startup_pulse() {
    let (mut cycle, mut ctl, mut link) = setup();
    assert!(ctl.settings().power);
    assert_eq!(cycle.step(Inputs::default(), &mut ctl, &mut link).hz, 0);
    ctl.apply(Request::SetPower(false)).unwrap();
    for now in [1, 100, 2000, 6000] {
        assert_eq!(cycle.step(ready(now), &mut ctl, &mut link).hz, 0);
    }
}

#[test]
fn uart_traffic_cannot_hide_sensor_expiry_or_a_door_pulse() {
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
        let output = cycle.step(input, &mut ctl, &mut link);
        assert_eq!(output.hz == 0, now == 450);
        let fresh = (100..5100).contains(&now);
        assert_eq!(output.pm, fresh.then_some(95));
        assert_eq!(output.th, fresh.then_some((246, 510)));
        assert_eq!(output.pm_fault, now == 5100);
        assert_eq!(output.th_fault, now == 5100);
    }
}

#[test]
fn update_wins_over_a_running_request() {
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
    assert!(cycle.step(ready(3), &mut ctl, &mut link).hz > 0);
    link.on_bytes(4, b"down update_fw\r", &mut ctl);
    assert!(link.update_hold());
    assert_eq!(cycle.step(ready(4), &mut ctl, &mut link).hz, 0);
}

#[test]
fn nominal_cycle_preserves_elite_rpm_and_expires_the_coarse_index_independently() {
    use purifier_core::{Mode, profile::Rpm};
    use purifier_profiles::wire::{MB5, MEB1, VB4, ZA1};
    use purifier_sensors::pm::CoarseIndex;
    for (product, sleep) in [(&MEB1, 470), (&MB5, 450), (&VB4, 490), (&ZA1, 420)] {
        let mut initial = board_3h::boot_settings();
        initial.mode = Mode::Sleep;
        let (link, mut ctl) = Front::for_product(Identity::default(), 0, initial, product).unwrap();
        let mut cycle =
            purifier_runtime::NominalCycle::new(board_3h::PM_STALE_MS, board_3h::TH_STALE_MS);
        assert!(
            cycle
                .step(Inputs::default(), None, &mut ctl, &link)
                .rpm
                .is_none()
        );
        let index = CoarseIndex::from_raw(40);
        let request = cycle.step(ready(10), Some((10, index)), &mut ctl, &link);
        assert_eq!(request.rpm.map(Rpm::get), Some(sleep));
        let mut pulse = ready(100);
        pulse.supervisor.seen.door_open = true;
        pulse.pm = Some((100, 25));
        assert!(cycle.step(pulse, None, &mut ctl, &link).rpm.is_none());
        assert_eq!(cycle.deadline(Instant::from_millis(100), 9999), 5000);
        let out = cycle.step(ready(5010), None, &mut ctl, &link);
        assert_eq!(out.air.coarse, None);
        assert_eq!(out.air.pm25, Some(25));
        assert_eq!(out.rpm.map(Rpm::get), Some(sleep));
    }
}
