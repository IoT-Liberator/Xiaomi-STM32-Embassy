//! Register vectors from offline stock replays and the existing 3H Rust timer.
use core::future::{Future, ready};
use purifier_core::{
    Controller, Door, Drive, Inhibit, Instant, Mode, Output, RpmMeter, Settings,
    fan::{Divider, FanDrive, FanHw, Level, StopPolicy, TimerCodec},
    motor::{MotorIo, MotorLoop, RpmLimits, RpmSupervisor},
    profile::{AirSample, Rpm, SpeedProfile},
};
use purifier_profiles::{
    MB3, MB5, MEB1, VB4, ZA1,
    motor::{self, Edge, MotorProfile},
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
    fn brake_drive(&mut self, _: Level) {
        panic!("no brake on fixture");
    }
}

fn replay(profile: &SpeedProfile, motor: MotorProfile, psc: u16, arr: &[u32], compare_offset: u32) {
    let hw = Timer::default();
    let mut fan = FanDrive::new(&hw, StopPolicy::ClockOnly, motor.codec);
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
fn timer_feedback_and_stop_for_each_product() {
    replay(
        &MB3,
        motor::MB3,
        0,
        &[
            577319, 339393, 291666, 186666, 179486, 172307, 164705, 159090, 148540, 143589, 139999,
            131764, 117894, 113130, 104282,
        ],
        0,
    );
    replay(
        &MEB1,
        motor::MEB1,
        71,
        &[
            8509, 6665, 5713, 4999, 4443, 3999, 3635, 3332, 3075, 2856, 2665, 2579, 2499, 2423,
            2351,
        ],
        0,
    );
    replay(
        &MB5,
        motor::MB5,
        71,
        &[
            8927, 7691, 4443, 3815, 3204, 2856, 2761, 2665, 2438, 2351, 2221, 1999,
        ],
        1,
    );
    replay(
        &VB4,
        motor::VB4,
        576,
        &[1023, 832, 580, 554, 476, 415, 389, 366, 346, 327, 315, 302],
        1,
    );
    replay(
        &ZA1,
        motor::ZA1,
        960,
        &[
            1189, 780, 588, 519, 485, 399, 366, 354, 330, 319, 300, 293, 269, 251, 231,
        ],
        1,
    );
    for (profile, low, edge) in [
        (motor::MB3, false, Edge::Rising),
        (motor::MEB1, true, Edge::Falling),
        (motor::MB5, false, Edge::Falling),
        (motor::VB4, false, Edge::Falling),
        (motor::ZA1, false, Edge::Falling),
    ] {
        assert_eq!((profile.active_low, profile.tach), (low, edge));
        assert!(profile.codec.divider(Rpm::new(1).unwrap()).is_none());
    }
}

struct Port<'a> {
    fan: FanDrive<&'a Timer, purifier_core::fan::RpmTimer>,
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
    fn feed(&mut self) {
        self.events.push("feed");
    }
}

#[test]
fn elite_request_survives_safety_then_stops_before_feed() {
    let mut ctl = Controller::for_profile(
        Settings {
            power: true,
            mode: Mode::Sleep,
            fan_level: 1,
            favorite_level: 0,
            child_lock: false,
            buzzer: true,
            brightness: 1,
        },
        &MEB1,
    )
    .unwrap();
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
    let mut runner = MotorLoop::new(RpmSupervisor::new(Some(limits)).unwrap(), 15, 500);
    let timer = Timer::default();
    let mut port = Port {
        fan: FanDrive::new(&timer, StopPolicy::ClockOnly, motor::MEB1.codec),
        target: ctl.demand_rpm(0, AirSample::default()),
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
    let mut unknown = MotorLoop::new(RpmSupervisor::new(None).unwrap(), 15, 500);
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
