//! The control task can be preempted immediately before publishing its decision.
use purifier_boards::{DOOR_CLOSE_STABLE_MS, DOOR_MAX_SAMPLE_GAP_MS};
use purifier_core::{Door, Instant, door::DoorFilter, profile::Rpm};
use purifier_profiles::{
    BufferedModel,
    motor::{self, MotorProfile, SwitchedOutputs},
    wire::product,
};
use purifier_runtime::motor::{Acknowledgement, Contacts, Requests};

const EDGE_STOP: [MotorProfile; 4] = [motor::MEB1, motor::MB5, motor::VB4, motor::ZA1];

fn contacts() -> Contacts {
    Contacts::new(DoorFilter::new(
        DOOR_CLOSE_STABLE_MS,
        DOOR_MAX_SAMPLE_GAP_MS,
    ))
}

fn at(ms: u64) -> Instant {
    Instant::from_millis(ms)
}

#[test]
fn a_reader_can_observe_a_brief_opening_without_consuming_the_control_event() {
    for profile in EDGE_STOP.into_iter().chain([motor::MB3]) {
        let control = Requests::new(profile);
        let mut inputs = contacts();
        assert!(!control.contact_interrupted());
        let _ = inputs.sample(&control, at(5), 1, false);
        assert!(control.contact_interrupted());

        // The cover has closed again while the control task is sending a reply.
        let _ = inputs.sample(&control, at(10), 0, false);
        assert!(control.contact_interrupted());
        assert_eq!(control.contacts(), 1);
        assert!(!control.contact_interrupted());

        // Consuming a transition cannot make a still-open contact look closed.
        let _ = inputs.sample(&control, at(15), 2, false);
        assert_eq!(control.contacts(), 2);
        assert!(control.contact_interrupted());
        let _ = inputs.sample(&control, at(20), 0, false);
        assert!(!control.contact_interrupted());
    }
}

#[test]
fn a_new_speed_cannot_overwrite_a_contact_stop_from_the_interrupt() {
    for profile in EDGE_STOP {
        let control = Requests::new(profile);
        let mut inputs = contacts();
        let rpm = Rpm::new(1201);
        let outputs = SwitchedOutputs {
            rail: true,
            ionizer: true,
            uv: true,
        };
        control.request(rpm, outputs);
        assert_eq!(control.command().speed, rpm);
        assert_eq!(control.command().outputs, outputs);
        assert_eq!(inputs.sample(&control, at(10), 1, true).door, Door::Open);
        control.request(Rpm::new(1500), outputs);
        // The control task has not received either edge. A qualified closure
        // alone cannot authorize either the old or the newer speed.
        let _ = inputs.sample(&control, at(15), 2, false);
        for ms in (20..70).step_by(5) {
            assert_eq!(
                inputs.sample(&control, at(ms), 0, false).door,
                Door::Unknown
            );
        }
        assert_eq!(inputs.sample(&control, at(70), 0, false).door, Door::Closed);
        assert_eq!(control.command().speed, None);
        assert_eq!(control.contacts(), 3);
        assert_eq!(control.contacts(), 0);
        control.request(None, SwitchedOutputs::default());
        control.request(rpm, outputs);
        assert_eq!(control.command().speed, rpm);
    }
}

#[test]
fn a_short_opening_inhibits_the_clock_without_cancelling_the_running_request() {
    let control = Requests::new(motor::MB3);
    let mut inputs = contacts();
    let rpm = Rpm::new(390);
    control.request(rpm, SwitchedOutputs::default());
    let _ = inputs.sample(&control, at(0), 1, true);
    assert_eq!(inputs.sample(&control, at(249), 1, false).door, Door::Open);
    assert!(!control.door_confirmed_open());
    for ms in (250..=300).step_by(5) {
        let _ = inputs.sample(&control, at(ms), 0, false);
    }
    assert_eq!(control.contacts(), 1);
    assert_eq!(control.command().speed, rpm);
    assert!(!control.take_contact_stop());
}

#[test]
fn a_sustained_opening_rejects_power_but_does_not_cancel_stall_backoff() {
    for running in [false, true] {
        let control = Requests::new(motor::MB3);
        let mut inputs = contacts();
        let rpm = Rpm::new(1600);
        control.request(rpm, SwitchedOutputs::default());
        let _ = inputs.sample(&control, at(0), 1, running);
        // Bounce resets the confirmation interval but keeps the interrupted run.
        let _ = inputs.sample(&control, at(50), 0, false);
        let _ = inputs.sample(&control, at(55), 1, false);
        assert!(!inputs.sample(&control, at(304), 1, false).confirmed);
        let event = inputs.sample(&control, at(305), 1, false);
        assert!(event.confirmed);
        assert_eq!(event.cancelled, running);
        assert!(control.door_confirmed_open());
        assert!(!inputs.sample(&control, at(310), 1, false).confirmed);
        // A stopped command in flight cannot consume the cancellation.
        control.request(None, SwitchedOutputs::default());
        control.request(rpm, SwitchedOutputs::default());
        for ms in (315..365).step_by(5) {
            let _ = inputs.sample(&control, at(ms), 0, false);
            assert!(control.door_confirmed_open());
        }
        let _ = inputs.sample(&control, at(365), 0, false);
        assert!(!control.door_confirmed_open());
        let expected = if running { None } else { rpm };
        assert_eq!(control.command().speed, expected);
        assert_eq!(control.take_contact_stop(), running);
        assert!(!control.take_contact_stop());
        assert_eq!(control.command().speed, expected);
        control.request(rpm, SwitchedOutputs::default());
        assert_eq!(control.command().speed, rpm);
    }
}

#[test]
fn local_power_cycles_are_distinct_from_confirmed_restart_gestures() {
    for model in BufferedModel::all() {
        let control = Requests::new(product(model).motor);
        assert!(!control.can_restart());
        control.latch(true);
        assert!(control.can_restart());
        control.acknowledge(Acknowledgement::LocalPowerOn);
        assert_eq!(
            control.take_clear(),
            model != purifier_profiles::Model::Mb3.expect_buffered()
        );
        assert!(!control.take_clear());
        control.acknowledge(Acknowledgement::ConfirmedRestart);
        assert!(control.take_clear());
        assert!(!control.take_clear());
    }
}

#[test]
fn an_opening_between_panel_confirmation_and_motor_pass_preserves_the_latch() {
    for model in BufferedModel::all() {
        for contact in [1, 2] {
            let control = Requests::new(product(model).motor);
            let mut inputs = contacts();
            control.latch(true);
            for ms in (0..=50).step_by(5) {
                let _ = inputs.sample(&control, at(ms), 0, false);
            }
            control.acknowledge(Acknowledgement::ConfirmedRestart);
            assert_eq!(
                inputs.sample(&control, at(55), contact, false).door,
                Door::Open
            );
            assert!(
                !control.take_clear(),
                "{model:?}: contact {contact} after confirmation"
            );
            assert!(!control.can_restart());
            // Neither gesture may leave a clear pending until the next closure.
            control.acknowledge(Acknowledgement::ConfirmedRestart);
            control.acknowledge(Acknowledgement::LocalPowerOn);
            for ms in (60..=110).step_by(5) {
                let _ = inputs.sample(&control, at(ms), 0, false);
                assert!(!control.take_clear(), "{model:?}: stale acknowledgement");
            }
            assert!(control.can_restart());
            control.acknowledge(Acknowledgement::ConfirmedRestart);
            assert!(control.take_clear());
        }
    }
}

#[test]
fn confirmation_requires_a_latched_fault_at_both_ends() {
    for model in BufferedModel::all() {
        let control = Requests::new(product(model).motor);
        control.acknowledge(Acknowledgement::ConfirmedRestart);
        control.latch(true);
        assert!(
            !control.take_clear(),
            "{model:?}: confirmed before the fault"
        );
        control.acknowledge(Acknowledgement::ConfirmedRestart);
        control.latch(false);
        assert!(!control.take_clear(), "{model:?}: fault already cleared");
        control.latch(true);
        assert!(!control.take_clear());
    }
}

#[test]
fn an_update_withdraws_all_outputs_in_the_same_command() {
    let control = Requests::new(motor::MEB1);
    control.request(
        Rpm::new(1000),
        SwitchedOutputs {
            rail: true,
            ionizer: true,
            uv: true,
        },
    );
    control.stop_for_update();
    let command = control.command();
    assert!(command.update);
    assert_eq!(command.speed, None);
    assert_eq!(command.outputs, SwitchedOutputs::default());
}
