//! Timer registers, speed reporting and the common motor supervisor.
use core::future::{Future, ready};
use purifier_core::{
    Door, Drive, Inhibit, Inputs, Instant, Output, RpmMeter,
    fan::{Divider, FanDrive, FanHw},
    motor::{MotorIo, MotorLoop, MotorStep, RpmLimits, RpmSupervisor, Safety},
    profile::{Rpm, SpeedProfile},
};
use purifier_profiles::{
    Model, catalogue,
    motor::{self, Edge, MotorProfile},
    wire::Product,
};
use std::cell::RefCell;

#[derive(Default)]
struct Timer(RefCell<Vec<Option<Divider>>>);
impl FanHw for &Timer {
    fn clock_stop(&mut self) {
        self.0.borrow_mut().push(None);
    }
    fn clock_start(&mut self, divider: Divider) {
        self.0.borrow_mut().push(Some(divider));
    }
}

fn replay(profile: &SpeedProfile, motor: MotorProfile, psc: u16, arr: &[u32], compare_offset: u32) {
    let hw = Timer::default();
    let mut fan = FanDrive::new(&hw, motor.codec);
    assert_eq!(profile.favorite_rpm.len(), arr.len());
    for (&rpm, &reload) in profile.favorite_rpm.iter().zip(arr) {
        let request = Drive::Run(Rpm::new(u16::try_from(rpm).unwrap()).unwrap());
        assert_eq!(fan.apply(request), request);
        let expected = Divider {
            psc,
            arr: reload,
            ccr: reload.div_ceil(2) - compare_offset,
        };
        assert_eq!(hw.0.borrow().last(), Some(&Some(expected)));
        assert_eq!(fan.apply(Drive::Stop), Drive::Stop);
        assert_eq!(hw.0.borrow().last(), Some(&None));
    }
    let mut tach = RpmMeter::new(motor.pulses_per_rev);
    assert_eq!(tach.add(0, 0), None);
    assert_eq!(tach.add(1000, 225), Some(900));
}

#[test]
fn every_model_drives_its_timer_reads_its_speed_and_stops() {
    replay(
        catalogue::mb3::PRODUCT.motor,
        motor::MB3,
        0,
        &[
            577319, 339393, 291666, 186666, 179486, 172307, 164705, 159090, 148540, 143589, 139999,
            131764, 117894, 113130, 104282,
        ],
        0,
    );
    replay(
        catalogue::meb1::PRODUCT.motor,
        motor::MEB1,
        71,
        &[
            8509, 6665, 5713, 4999, 4443, 3999, 3635, 3332, 3075, 2856, 2665, 2579, 2499, 2423,
            2351,
        ],
        0,
    );
    replay(
        catalogue::mb5::PRODUCT.motor,
        motor::MB5,
        71,
        &[
            8927, 7691, 4443, 3815, 3204, 2856, 2761, 2665, 2438, 2351, 2221, 1999,
        ],
        1,
    );
    replay(
        catalogue::vb4::PRODUCT.motor,
        motor::VB4,
        576,
        &[1023, 832, 580, 554, 476, 415, 389, 366, 346, 327, 315, 302],
        1,
    );
    replay(
        catalogue::za1::PRODUCT.motor,
        motor::ZA1,
        960,
        &[
            1189, 780, 588, 519, 485, 399, 366, 354, 330, 319, 300, 293, 269, 251, 231,
        ],
        1,
    );
    for (profile, board, low, edge) in [
        (
            motor::MB3,
            catalogue::mb3::PRODUCT.board,
            false,
            Edge::Rising,
        ),
        (
            motor::MEB1,
            catalogue::meb1::PRODUCT.board,
            true,
            Edge::Falling,
        ),
        (
            motor::MB5,
            catalogue::mb5::PRODUCT.board,
            false,
            Edge::Falling,
        ),
        (
            motor::VB4,
            catalogue::vb4::PRODUCT.board,
            false,
            Edge::Falling,
        ),
        (
            motor::ZA1,
            catalogue::za1::PRODUCT.board,
            false,
            Edge::Falling,
        ),
    ] {
        let pins = board.schematic().unwrap();
        assert_eq!((pins.motor_active_low, pins.feedback), (low, edge));
        assert!(profile.codec.divider(Rpm::new(1).unwrap()).is_none());
    }
}

#[test]
fn reported_speed_follows_the_protocol_even_on_timers_with_whole_hz_resolution() {
    assert_eq!(
        purifier_profiles::wire::product(Model::Mb3.expect_buffered()).reported_target(1199),
        1196
    );
    for product in [
        purifier_profiles::wire::product(Model::Meb1.expect_buffered()),
        purifier_profiles::wire::product(Model::Mb5.expect_buffered()),
        purifier_profiles::wire::product(Model::Vb4.expect_buffered()),
        purifier_profiles::wire::product(Model::Za1.expect_buffered()),
    ] {
        assert_eq!(product.reported_target(1199), 1199);
    }
}

#[test]
fn nominal_updates_follow_the_timer_step_without_delaying_a_real_change() {
    for (product, whole_hz) in [
        (
            purifier_profiles::wire::product(Model::Mb3.expect_buffered()),
            true,
        ),
        (
            purifier_profiles::wire::product(Model::Meb1.expect_buffered()),
            false,
        ),
        (
            purifier_profiles::wire::product(Model::Mb5.expect_buffered()),
            true,
        ),
        (
            purifier_profiles::wire::product(Model::Vb4.expect_buffered()),
            true,
        ),
        (
            purifier_profiles::wire::product(Model::Za1.expect_buffered()),
            true,
        ),
    ] {
        let motor = product.motor;
        let mut safety = motor.supervisor(product.speeds);
        let timer = Timer::default();
        let mut fan = FanDrive::new(&timer, motor.codec);
        for (ms, request, contact, coarse, fine, changed) in [
            (0, 1200, Door::Closed, 1200, 1200, true),
            (50, 1203, Door::Closed, 1203, 1200, false),
            (500, 1203, Door::Closed, 1203, 1203, !whole_hz),
            (501, 1204, Door::Closed, 1204, 1203, whole_hz),
            (999, 1208, Door::Closed, 1204, 1203, false),
            (1000, 1208, Door::Closed, 1204, 1208, !whole_hz),
            (1001, 1208, Door::Closed, 1208, 1208, whole_hz),
            (1002, 1209, Door::Open, 0, 0, true),
            (1501, 1209, Door::Closed, 0, 0, false),
            (1502, 1209, Door::Closed, 1209, 1209, true),
        ] {
            safety.request_speed(Rpm::new(request));
            let out = safety.decide(
                Instant::from_millis(ms),
                Inputs {
                    door: contact,
                    tach_pulses: 1,
                },
            );
            timer.0.borrow_mut().clear();
            let applied = fan.apply(out.drive);
            let expected =
                Rpm::new(if whole_hz { coarse } else { fine }).map_or(Drive::Stop, Drive::Run);
            assert_eq!(applied, expected, "{:?} at {ms} ms", product.model);
            assert_eq!(
                !timer.0.borrow().is_empty(),
                changed,
                "{:?} at {ms} ms",
                product.model
            );
        }
    }
}

#[test]
fn each_distinct_timer_period_is_rate_limited_including_adjacent_hz_aliases() {
    for product in [
        purifier_profiles::wire::product(Model::Mb3.expect_buffered()),
        purifier_profiles::wire::product(Model::Meb1.expect_buffered()),
        purifier_profiles::wire::product(Model::Mb5.expect_buffered()),
        purifier_profiles::wire::product(Model::Vb4.expect_buffered()),
        purifier_profiles::wire::product(Model::Za1.expect_buffered()),
    ] {
        let motor = product.motor;
        let limits = motor.limits_for(product.speeds).unwrap();
        let timer = Timer::default();
        let mut drive = FanDrive::new(&timer, motor.codec);
        let mut safety = motor.supervisor(product.speeds);
        let mut previous = None;
        let mut last_change = None;
        let mut now = 0;
        for value in limits.minimum.get()..=limits.maximum.get() {
            let speed = Rpm::new(value).unwrap();
            let period = motor.codec.divider(speed).unwrap();
            let changed = Some(period) != previous;
            safety.request_speed(Some(speed));
            let input = Inputs {
                door: Door::Closed,
                tach_pulses: 1,
            };
            if let Some(at) = last_change {
                now += 1;
                let early = safety.decide(Instant::from_millis(now), input);
                assert_eq!(
                    early.drive == Drive::Run(speed),
                    !changed,
                    "{:?} at {value} RPM {period:?}",
                    product.model
                );
                if changed {
                    now = at + 500;
                }
            }
            let allowed = safety.decide(Instant::from_millis(now), input);
            assert_eq!(allowed.drive, Drive::Run(speed));
            timer.0.borrow_mut().clear();
            assert_eq!(drive.apply(allowed.drive), allowed.drive);
            if changed {
                assert_eq!(timer.0.borrow().as_slice(), [None, Some(period)]);
                last_change = Some(now);
                previous = Some(period);
            } else {
                assert!(
                    timer.0.borrow().is_empty(),
                    "{:?} at {value} RPM",
                    product.model
                );
            }
        }
    }
}

#[test]
fn changing_only_the_timer_keeps_the_radio_contract() {
    use miio_device::profile::{Dialect, Profile};
    let target = Rpm::new(1199).unwrap();
    let other_timer = Product {
        wire: purifier_profiles::wire::product(Model::Mb3.expect_buffered()).wire,
        motor: MotorProfile {
            codec: motor::MEB1.codec,
            ..motor::MB3
        },
        ..*purifier_profiles::wire::product(Model::Mb3.expect_buffered())
    };
    assert_eq!(other_timer.reported_target(target.get()), 1196);
    assert_ne!(
        other_timer.motor.codec.divider(target),
        purifier_profiles::wire::product(Model::Mb3.expect_buffered())
            .motor
            .codec
            .divider(target)
    );
    let other_radio = Product {
        wire: Profile {
            dialect: Dialect::Mapped,
            ..purifier_profiles::wire::product(Model::Mb3.expect_buffered()).wire
        },
        ..*purifier_profiles::wire::product(Model::Mb3.expect_buffered())
    };
    assert_eq!(other_radio.reported_target(target.get()), 1199);
    assert_eq!(
        other_radio.motor.codec.divider(target),
        purifier_profiles::wire::product(Model::Mb3.expect_buffered())
            .motor
            .codec
            .divider(target)
    );
    assert_eq!(other_radio.reported_target(0), 0);
    assert_eq!(other_timer.reported_target(0), 0);
}

#[test]
fn an_unusable_limit_never_falls_back_to_another_calibration() {
    let broken = |limits| MotorProfile {
        limits: Some(limits),
        ..motor::MB3
    };
    let reversed = SpeedProfile {
        sleep_rpm: 2100,
        ..*catalogue::meb1::PRODUCT.motor
    };
    for mut supervisor in [
        broken(RpmLimits {
            maximum: Rpm::new(384).unwrap(),
            ..motor::MB3_LIMITS
        })
        .supervisor(catalogue::mb3::PRODUCT.motor),
        broken(RpmLimits {
            stall_window_ms: 0,
            ..motor::MB3_LIMITS
        })
        .supervisor(catalogue::mb3::PRODUCT.motor),
        motor::MEB1.supervisor(&reversed),
    ] {
        supervisor.request_speed(Rpm::new(1000));
        let out = supervisor.decide(
            Instant::from_millis(0),
            Inputs {
                door: Door::Closed,
                tach_pulses: 0,
            },
        );
        assert_eq!(out.drive, Drive::Stop);
        assert!(out.inhibit.contains(Inhibit::PARAMS_UNKNOWN));
    }
}

struct Port<'a> {
    fan: FanDrive<&'a Timer>,
    target: Option<Rpm>,
    door: Door,
    decision: Option<Output<Rpm>>,
    rpm: Option<u16>,
    events: Vec<&'static str>,
    pulses: u32,
}

impl MotorIo<Rpm> for Port<'_> {
    fn wait(&mut self) -> impl Future<Output = Instant> {
        ready(Instant::from_millis(0))
    }
    fn feed(&mut self) {
        self.events.push("feed");
    }
}

impl MotorStep<Rpm> for Port<'_> {
    fn door(&mut self, _: Instant) -> Door {
        self.door
    }
    fn pulses(&mut self) -> u32 {
        self.events.push("sample");
        self.pulses
    }
    fn measured(&mut self, rpm: u16) {
        self.rpm = Some(rpm);
    }
    fn requested(&self) -> Option<Rpm> {
        self.target
    }
    fn take_clear(&mut self) -> bool {
        false
    }
    fn cleared(&mut self) {
        panic!("no clear requested")
    }
    fn apply(&mut self, _: Door, decision: Output<Rpm>) -> Drive<Rpm> {
        self.events.push("apply");
        self.decision = Some(decision);
        self.fan.apply(decision.drive)
    }
    fn report(&mut self, decision: Output<Rpm>, applied: Drive<Rpm>, _: bool) {
        self.events.push("publish");
        assert_eq!(decision.drive, applied);
    }
}

#[test]
fn synchronous_drive_restores_the_latch_and_leaves_the_watchdog_to_the_caller() {
    let mut runner = MotorLoop::start(
        motor::MB3.supervisor(catalogue::mb3::PRODUCT.motor),
        15,
        true,
    );
    let timer = Timer::default();
    let mut port = Port {
        fan: FanDrive::new(&timer, motor::MB3.codec),
        target: Rpm::new(1200),
        door: Door::Closed,
        decision: None,
        rpm: None,
        events: Vec::new(),
        pulses: 0,
    };
    assert!(runner.latched());
    assert_eq!(
        runner.drive(Instant::from_millis(0), &mut port),
        Drive::Stop
    );
    assert!(runner.latched());
    assert_eq!(port.events, ["sample", "apply", "publish"]);
    assert!(timer.0.borrow().iter().all(Option::is_none));
}

#[test]
fn an_open_door_stops_the_motor_in_the_same_pass_and_the_deadline_is_fed_last() {
    // Test timings only. Product timing and routing need separate qualification.
    let limits = RpmLimits {
        minimum: Rpm::new(470).unwrap(),
        maximum: Rpm::new(1700).unwrap(),
        stall_threshold: Rpm::new(470).unwrap(),
        spinup_grace_ms: 1000,
        stall_window_ms: 2000,
        retry_backoff_ms: 5000,
        max_retries: 2,
        healthy_reset_ms: 10000,
        min_change_interval_ms: 500,
    };
    let mut runner = MotorLoop::new(
        RpmSupervisor::for_timer(Some(limits), motor::MEB1.codec),
        15,
        500,
    );
    let timer = Timer::default();
    let mut port = Port {
        fan: FanDrive::new(&timer, motor::MEB1.codec),
        target: Rpm::new(470),
        door: Door::Closed,
        decision: None,
        rpm: None,
        events: Vec::new(),
        pulses: 0,
    };
    runner.pass(Instant::from_millis(0), &mut port);
    assert_eq!(
        port.decision.unwrap().drive,
        Drive::Run(Rpm::new(470).unwrap())
    );
    assert_eq!(
        timer.0.borrow().last(),
        Some(&Some(Divider {
            psc: 71,
            arr: 8509,
            ccr: 4255
        }))
    );
    port.target = Rpm::new(471);
    runner.pass(Instant::from_millis(499), &mut port);
    assert_eq!(
        port.decision.unwrap().drive,
        Drive::Run(Rpm::new(470).unwrap())
    );
    runner.pass(Instant::from_millis(500), &mut port);
    assert_eq!(
        port.decision.unwrap().drive,
        Drive::Run(Rpm::new(471).unwrap())
    );
    assert_ne!(timer.0.borrow().last().unwrap().unwrap().arr, 8509);
    port.door = Door::Open;
    runner.pass(Instant::from_millis(501), &mut port);
    assert_eq!(port.decision.unwrap().drive, Drive::Stop);
    assert!(port.decision.unwrap().inhibit.contains(Inhibit::DOOR));
    assert_eq!(timer.0.borrow().last(), Some(&None));
    port.pulses = 225;
    runner.pass(Instant::from_millis(1000), &mut port);
    assert_eq!(port.rpm, Some(900));
    let mut unknown = MotorLoop::new(RpmSupervisor::for_timer(None, motor::MEB1.codec), 15, 500);
    port.door = Door::Closed;
    unknown.pass(Instant::from_millis(0), &mut port);
    assert!(
        port.decision
            .unwrap()
            .inhibit
            .contains(Inhibit::PARAMS_UNKNOWN)
    );
    assert_eq!(
        port.events,
        ["sample", "apply", "publish", "feed"].repeat(6)
    );
}
