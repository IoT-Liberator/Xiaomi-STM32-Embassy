//! Sensirion I²C failures must retire both words. Neither a missing probe
//! nor a bad checksum can invalidate particles or delay the contact.
use super::{ask, boot, power_on, reply, run, start};

const GET: &str = "get_properties 3 1 3 7";
const BOTH: &str = "result 3 1 0 47 3 7 0 22";
const MISSING: &str = "result 3 1 -4004 3 7 -4004";

profile_tests!(checksum, rmb1);
fn checksum(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    ask(&mut b, GET, BOTH);
    let probe = b.sht4x.clone().unwrap();
    let before = probe.borrow().frames_read;
    probe.borrow_mut().corrupt_crc = true;
    run(&mut b, 1200);
    assert!(probe.borrow().frames_read > before);
    assert_eq!(reply(&mut b, GET), MISSING, "bad climate CRC accepted");
    ask(&mut b, "get_properties 3 4", "result 3 4 0 74");
    probe.borrow_mut().corrupt_crc = false;
    run(&mut b, 1200);
    ask(&mut b, GET, BOTH);
    assert_eq!(b.fan.borrow().run_episodes, 1);
}

profile_tests!(hot_plug, rmb1);
fn hot_plug(id: &str) {
    let mut b = start(id);
    let probe = b.sht4x.clone().unwrap();
    probe.borrow_mut().silent = true;
    run(&mut b, 3000);
    power_on(&mut b);
    ask(&mut b, GET, MISSING);
    probe.borrow_mut().silent = false;
    run(&mut b, 1400);
    ask(&mut b, GET, BOTH);
    probe.borrow_mut().silent = true;
    run(&mut b, 1400);
    ask(&mut b, GET, MISSING);
    b.set_guard(true);
    run(&mut b, 20);
    assert_eq!(b.fan.borrow().clock_hz(), 0);
    assert_eq!(probe.borrow().unknown_commands, 0);
}

profile_tests!(no_probe, mb4, mb4a);
fn no_probe(id: &str) {
    let mut b = boot(id);
    assert!(b.sht4x.is_none());
    ask(&mut b, GET, "result 3 1 -4005 3 7 -4005");
    ask(&mut b, "get_properties 14 1", "result 14 1 -4005");
}

profile_tests!(fahrenheit_overflow, rmb1);
fn fahrenheit_overflow(id: &str) {
    use firmware_scenarios::assembly::Display;
    let mut b = start(id);
    b.sht4x.as_ref().unwrap().borrow_mut().temp_deci_c = 405;
    run(&mut b, 3000);
    power_on(&mut b);
    let temperature = |board: &super::ProductBoard| {
        let Display::Digits(display) = &board.display else {
            unreachable!()
        };
        [6, 4].map(|i| display.borrow().ram[i] & 127)
    };
    assert_eq!(temperature(&b), [0x66, 0x3f]);
    ask(&mut b, "set_properties 14 1 2", "result 14 1 0");
    run(&mut b, 150);
    // 40°C is 104°F. Never display 04°F when the tens digit overflows.
    assert_eq!(temperature(&b), [0; 2]);
    ask(&mut b, "get_properties 3 7", "result 3 7 0 40");
    b.sht4x.as_ref().unwrap().borrow_mut().temp_deci_c = 225;
    run(&mut b, 1500);
    assert_eq!(temperature(&b), [7, 6]);
}

profile_tests!(detail_withdrawal, rmb1);
fn detail_withdrawal(id: &str) {
    let mut b = boot(id);
    power_on(&mut b);
    ask(&mut b, GET, BOTH);
    ask(&mut b, "get_properties 91 1", "result 91 1 0 1");
    ask(
        &mut b,
        r#"air_set 91 53 "010000000100000000""#,
        "result 91 53 0",
    );
    ask(
        &mut b,
        r#"air_set 91 53 "0100000002000000030004""#,
        "result 91 53 0",
    );
    let temperature = |b: &mut super::ProductBoard| {
        let line = reply(b, "air_get 91 54");
        let page = line
            .strip_prefix("result 91 54 0 \"")
            .unwrap()
            .strip_suffix('"')
            .unwrap();
        assert!(page.starts_with("010000000200000000040000"));
        (
            u8::from_str_radix(&page[24..26], 16).unwrap() & 0x30,
            page[26..40].to_owned(),
        )
    };
    assert_eq!(temperature(&mut b), (0x30, "010000dc000000".to_owned()));
    b.sht4x.clone().unwrap().borrow_mut().corrupt_crc = true;
    run(&mut b, 1200);
    ask(&mut b, GET, MISSING);
    assert_eq!(
        temperature(&mut b),
        (0, "00000000000000".to_owned()),
        "stale details after bad CRC"
    );
}
