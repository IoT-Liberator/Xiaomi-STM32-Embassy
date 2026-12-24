//! The curves over service 91 (91:30-91:33) with the speeds a 3H keeps in its
//! EEPROM. The common test covers the curve itself on every board.

mod common;
use common::*;

fn fields(s: &mut Sim) -> Vec<String> {
    s.host_get(91, 30).trim_matches('"').split(',').map(str::to_owned).collect()
}

/// Bit 2 of 91:2 is there from the first answer on, before the EEPROM is read.
#[test]
fn the_curve_is_offered_from_the_start_and_waits_for_its_parameters() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    assert!(s.host_now() < 1500);
    assert_ne!(s.host_get(91, 2).parse::<u32>().unwrap() & 2, 0, "curve: capability bit 2 missing");
    let f = fields(&mut s);
    assert_eq!((f.len(), f[4].as_str()), (16, "0"), "curve: {f:?}");
}

#[test]
fn a_curve_write_is_applied_and_reported() {
    let Some(mut s) = prepare_link() else { return };
    s.establish();
    let since = s.host_now();
    assert_eq!(s.host_set(91, 31, "\"0,3,120,5,4\""), 0, "curve: SetCurve refused");
    s.host_run(1000);
    let reports = s.b.host.values_since(91, 30, since);
    assert!(reports.iter().any(|r| r.contains(",1,3,120,5,4,")), "curve: 91:30 not reported with the new parameters: {reports:?}");
    for bad in ["0,0,100,0,5", "0,1,59,0,5", "0,1,100,41,5", "0,1,100,0,6", "2,1,100,0,5"] {
        assert_eq!(s.host_set(91, 31, &format!("\"{bad}\"")), -4005, "curve: {bad}");
    }
}

/// The first set brings a report that says the curve is in use, and a switch on
/// a condition is taken from then on. After a restart of this controller alone
/// the parameters are gone, and the host has to send them again.
#[test]
fn the_first_write_puts_the_curve_in_use_until_a_restart() {
    let Some(mut s) = prepare_with(|o| o.after_reset = cortexsim_purifier::board::AfterReset::Boot) else { return };
    s.establish();
    s.host_run(FIRST_START_MS);
    for _ in 0..2 {
        let f = fields(&mut s);
        assert_eq!((f[4].as_str(), f[5].as_str(), f[9].as_str()), ("0", "0", "0"), "curve: {f:?}");
        let since = s.host_now();
        assert_eq!(s.host_set(91, 31, "\"0,7,100,0,5\""), 0);
        assert_eq!(s.host_set(91, 31, "\"1,8,100,0,1\""), 0);
        s.host_run(1000);
        let reports = s.b.host.values_since(91, 30, since);
        let in_use = |r: &String| r.trim_matches('"').split(',').nth(4) == Some("1");
        let first = reports.iter().find(|r| in_use(r)).unwrap_or_else(|| panic!("curve: never reported in use: {reports:?}"));
        assert!(first.contains(",1,7,100,0,5,"), "curve: {first}");
        let generation = fields(&mut s)[2].clone();
        assert_eq!(s.host_set(91, 32, &format!("\"1,{generation},1,8,0\"")), 0, "curve: switch refused");
        s.host_run(300);
        assert_eq!(s.host_get(2, 5), "1", "curve: not in Sleep");
        // SCB.AIRCR: a reset that the firmware did not ask for.
        let resets = s.b.reset_log.len();
        s.write32(0xE000_ED0C, 0x05FA_0004);
        s.host_run(4000);
        assert_eq!(s.b.reset_log.len(), resets + 1);
        assert_eq!(s.host_get(91, 1), "1");
    }
}

/// A new sleep speed of the unit moves the first anchor of a running curve.
#[test]
fn the_curve_follows_the_speeds_of_the_unit() {
    let Some(mut s) = prepare_link() else { return };
    s.b.pms.borrow_mut().pm25 = 0;
    // The six level speeds, slots 0x45 to 0x4A.
    for (i, rpm) in [390u32, 770, 1300, 1600, 1900, 2150].into_iter().enumerate() {
        for (j, b) in rpm.to_le_bytes().into_iter().enumerate() {
            s.b.ee.borrow_mut().poke(0x0200 + 4 * i + j, b);
        }
    }
    s.establish();
    s.host_run(FIRST_START_MS);
    assert_eq!(s.host_set(91, 31, "\"0,1,100,0,5\""), 0);
    s.host_run(35_000);
    assert_eq!(s.clock(), hz::LOWEST);
    assert_eq!(s.host_set(10, 6, "600"), 0, "curve: sleep speed refused");
    s.host_run(20_000);
    assert_eq!(s.clock(), 150, "curve: the first anchor did not follow");
}
