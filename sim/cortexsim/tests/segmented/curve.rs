//! Exercise the negotiated AutoCurve service on the controller, including
//! its conditional updates. No host-side curve calculator is linked here.
use super::{
    ask, boot, particle_uart::Stack, power_on, reference, reply, run, sleep_hz, start,
    ProductBoard, STACK_BASE,
};

fn probe(b: &mut ProductBoard) {
    ask(b, "get_properties 91 1", "result 91 1 0 1");
    let capabilities = reply(b, "get_properties 91 2");
    let mask: u16 = capabilities
        .strip_prefix("result 91 2 0 ")
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        mask & 258,
        258,
        "curve or cooperative Auto capability missing"
    );
}

// Auto and Sleep offsets are signed. Only the running observation,
// target and ramp may be absent.
fn curve(b: &mut ProductBoard) -> [Option<i32>; 16] {
    let line = reply(b, "get_properties 91 30");
    let fields = line
        .strip_prefix("result 91 30 0 \"")
        .unwrap()
        .strip_suffix('"')
        .unwrap();
    fields
        .split(',')
        .enumerate()
        .map(|(index, v)| match v {
            "-" if index >= 13 => None,
            v => Some(v.parse::<i32>().unwrap()),
        })
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

pub(super) const AUTO: &str = r#"set_properties 91 31 "0,101,110,1,5""#;
const ACCEPTED: &str = "result 91 31 0";

profile_tests!(parameters);
fn parameters(id: &str) {
    let mut b = start(id);
    let stack = Stack::mark(&mut b.mcu, STACK_BASE, 0x2000_2000);
    run(&mut b, 3000);
    assert!(!b.host.lines.iter().any(|(_, line)| line.contains(" 91 ")));
    probe(&mut b);
    let initial = curve(&mut b);
    assert_eq!(&initial[4..7], &[Some(1), Some(0), Some(100)]);
    ask(&mut b, AUTO, ACCEPTED);
    let accepted = curve(&mut b);
    assert_eq!(
        &accepted[4..9],
        &[Some(1), Some(101), Some(110), Some(1), Some(5)],
        "Auto settings missing"
    );
    assert_eq!(&accepted[9..13], &initial[9..13]);
    ask(&mut b, AUTO, ACCEPTED);
    assert_eq!(&curve(&mut b)[..13], &accepted[..13]);
    ask(
        &mut b,
        r#"set_properties 91 31 "0,102,100,-20,5""#,
        ACCEPTED,
    );
    assert_eq!(
        &curve(&mut b)[5..9],
        &[Some(102), Some(100), Some(-20), Some(5)],
        "negative offset lost"
    );
    assert_eq!(b.fan.borrow().run_episodes, 0);
    stack.report(id, &b.mcu);
}

profile_tests!(invalid_parameters);
fn invalid_parameters(id: &str) {
    let mut b = boot(id);
    probe(&mut b);
    ask(&mut b, AUTO, ACCEPTED);
    let before = curve(&mut b);
    for invalid in [
        "0,0,100,0,5",
        "0,1,59,0,5",
        "0,1,100,41,5",
        "0,1,100,0,6",
        "2,1,201,0,5",
        "2,0,100,0,5",
        "3,1,100,0,5",
    ] {
        ask(
            &mut b,
            &format!("set_properties 91 31 \"{invalid}\""),
            "result 91 31 -4005",
        );
    }
    assert_eq!(&curve(&mut b)[..13], &before[..13]);
    assert_eq!(b.fan.borrow().run_episodes, 0);
}

profile_tests!(generation);
fn generation(id: &str) {
    let mut b = boot(id);
    probe(&mut b);
    let generation = u16::try_from(curve(&mut b)[2].unwrap()).unwrap();
    let next = generation.wrapping_add(1);
    let command = |gen: u16, value: &str| format!("set_properties 91 33 \"{gen},{value}\"");
    ask(&mut b, &command(generation, "1,1"), "result 91 33 0");
    assert_eq!(
        &curve(&mut b)[..3],
        &[Some(1), Some(1), Some(i32::from(next))]
    );
    ask(&mut b, &command(generation, "0,0"), "result 91 33 -4006");
    ask(&mut b, &command(next, "-,-"), "result 91 33 -4005");
    ask(&mut b, &command(next, "0,3"), "result 91 33 -4003");
    assert_eq!(
        &curve(&mut b)[..3],
        &[Some(1), Some(1), Some(i32::from(next))],
        "stale request changed settings"
    );
    assert_eq!(b.fan.borrow().clock_hz(), sleep_hz(id));
    ask(&mut b, &command(next, "0,-"), "result 91 33 0");
    assert_eq!(b.fan.borrow().clock_hz(), 0);
}

profile_tests!(switch);
fn switch(id: &str) {
    let mut b = boot(id);
    probe(&mut b);
    power_on(&mut b);
    ask(&mut b, r#"set_properties 91 31 "1,8,100,0,1""#, ACCEPTED);
    let generation = u16::try_from(curve(&mut b)[2].unwrap()).unwrap();
    let switch = |generation: u16| format!("set_properties 91 32 \"1,{generation},1,8,0\"");
    ask(
        &mut b,
        &switch(generation.wrapping_sub(1)),
        "result 91 32 -4006",
    );
    ask(&mut b, "get_properties 2 4", "result 2 4 0 0");
    ask(&mut b, &switch(generation), "result 91 32 0");
    ask(&mut b, "get_properties 2 4", "result 2 4 0 1");
    let fields = curve(&mut b);
    assert_eq!(fields[2], Some(i32::from(generation)));
    assert_eq!(&fields[9..13], &[Some(8), Some(100), Some(0), Some(1)]);
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(minute_mean);
fn minute_mean(id: &str) {
    let [minimum, at_20, _, at_55, at_100, maximum] = reference(id).auto_rpm;
    let mut b = start(id);
    {
        let mut sensor = b.pms.borrow_mut();
        sensor.pm25 = 20;
        sensor.words[0] = 0;
        sensor.words[9] = 0;
    }
    run(&mut b, 3500);
    probe(&mut b);
    power_on(&mut b);
    let fresh = curve(&mut b);
    assert_eq!(
        (fresh[4], fresh[5], fresh[9], fresh[13], fresh[14]),
        (Some(1), Some(0), Some(0), None, Some(at_20)),
        "Auto ignored fresh particles before the mean"
    );

    run(&mut b, 30_000);
    assert_eq!(&curve(&mut b)[13..], &[Some(200), Some(at_20), Some(at_20)]);
    assert_eq!(b.fan.borrow().clock_hz() * 4, at_20 as u32);
    b.pms.borrow_mut().pm25 = 60;
    run(&mut b, 3000);
    ask(&mut b, "get_properties 3 4", "result 3 4 0 60");
    let rising = curve(&mut b);
    assert!((201..600).contains(&rising[13].unwrap()), "{rising:?}");
    assert!(
        (at_20 + 1..at_55).contains(&rising[14].unwrap()),
        "{rising:?}"
    );

    // At 60 the target is one ninth of the way from 55 to 100. The
    // 1% dead band can hold the last accepted target below this value.
    run(&mut b, 80_000);
    let settled = curve(&mut b);
    assert_eq!(settled[13], Some(600));
    let target = at_55 + (at_100 - at_55 + 4) / 9;
    let deadband = (maximum - minimum + 50) / 100;
    let accepted = settled[14].unwrap();
    assert!(
        (target - deadband..=target).contains(&accepted),
        "{settled:?}"
    );
    assert_eq!(settled[15], Some(accepted), "unfinished ramp");
    assert!((b.fan.borrow().clock_hz() * 4).abs_diff(accepted as u32) <= 4);

    // A full ring must still expire five seconds after the last good frame.
    b.pms.borrow_mut().enabled = false;
    run(&mut b, 3000);
    assert_eq!(curve(&mut b)[13], Some(600), "mean expired too early");
    run(&mut b, 3000);
    ask(&mut b, "get_properties 3 4", "result 3 4 -4004");
    let silent = curve(&mut b);
    assert_eq!(silent[13], None, "silent sensor left the mean valid");
    assert_eq!(silent[14], Some(minimum));
    assert!(
        (minimum + 1..accepted).contains(&silent[15].unwrap()),
        "{silent:?}"
    );
    run(&mut b, 37_000);
    assert_eq!(&curve(&mut b)[13..], &[None, Some(minimum), Some(minimum)]);
    assert_eq!(b.fan.borrow().clock_hz(), sleep_hz(id));
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(coarse_floor);
fn coarse_floor(id: &str) {
    let mut b = start(id);
    b.pms.borrow_mut().words[0] = 100;
    run(&mut b, 3000);
    probe(&mut b);
    power_on(&mut b);
    ask(&mut b, "get_properties 91 15", "result 91 15 0 100");
    let maximum = reference(id).auto_rpm[5];
    let fields = curve(&mut b);
    assert_eq!(fields[14], Some(maximum), "coarse floor missed maximum");
    assert!(fields[15].unwrap() < maximum, "ramp bypassed");
}

profile_tests!(contact_inhibits_start);
fn contact_inhibits_start(id: &str) {
    let mut b = boot(id);
    probe(&mut b);
    ask(&mut b, AUTO, ACCEPTED);
    b.set_guard(true);
    run(&mut b, 20);
    let initial = curve(&mut b);
    let generation = initial[2].unwrap();
    ask(
        &mut b,
        &format!(r#"set_properties 91 32 "0,{generation},0,101,1""#),
        "result 91 32 -4006",
    );
    ask(
        &mut b,
        &format!(r#"set_properties 91 33 "{generation},1,0""#),
        "result 91 33 -4006",
    );
    assert_eq!(&curve(&mut b)[..3], &initial[..3]);
    b.set_guard(false);
    run(&mut b, 650);
    assert_eq!(b.fan.borrow().run_episodes, 0, "deferred curve start");
    power_on(&mut b);
}

profile_tests!(cap_reaches_motor);
fn cap_reaches_motor(id: &str) {
    let mut b = boot(id);
    probe(&mut b);
    ask(&mut b, r#"set_properties 91 31 "0,101,110,1,0""#, ACCEPTED);
    power_on(&mut b);
    run(&mut b, 1500);
    let fields = curve(&mut b);
    let minimum = Some(reference(id).auto_rpm[0]);
    assert_eq!(
        (fields[14], fields[15]),
        (minimum, minimum),
        "host cap did not reach Auto"
    );
    assert_eq!(b.fan.borrow().clock_hz(), sleep_hz(id));
    ask(&mut b, r#"set_properties 91 31 "0,102,110,1,5""#, ACCEPTED);
    run(&mut b, 1500);
    assert!(b.fan.borrow().clock_hz() > sleep_hz(id));
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(local_change_invalidates_remote);
fn local_change_invalidates_remote(id: &str) {
    let mut b = boot(id);
    probe(&mut b);
    power_on(&mut b);
    let generation = u16::try_from(curve(&mut b)[2].unwrap()).unwrap();
    let mode = usize::from(super::keys(id) != super::Keys::Combined);
    super::press(&mut b, mode, 120);
    ask(
        &mut b,
        &format!(r#"set_properties 91 33 "{generation},0,0""#),
        "result 91 33 -4006",
    );
    ask(
        &mut b,
        "get_properties 2 1 2 4",
        "result 2 1 0 true 2 4 0 1",
    );
    assert_eq!(
        curve(&mut b)[2],
        Some(i32::from(generation.wrapping_add(1)))
    );
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(carbon_policy);
fn carbon_policy(id: &str) {
    let mut b = boot(id);
    crate::auto_policy::carbon(|request| reply(&mut b, request.strip_prefix("down ").unwrap()));
}

profile_tests!(custom_response);
fn custom_response(id: &str) {
    let mut b = start(id);
    b.pms.borrow_mut().pm25 = 35;
    run(&mut b, 3500);
    probe(&mut b);
    power_on(&mut b);
    crate::auto_policy::custom(reference(id).auto_rpm, |request| {
        reply(&mut b, request.strip_prefix("down ").unwrap())
    });
}
