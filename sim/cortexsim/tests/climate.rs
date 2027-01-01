//! The 3H's SHT3x on I2C1 through the MIIO link: 3:8 temperature, 3:7 humidity, 91:3 bit 3
//! climate fault.

mod harness;
use harness::{
    image::{slot_with_clean_air, slot_with_host},
    profile::hz,
    sim::{MiioLink, Sim},
};

const NONE: &str = "-4004";

fn expected(temp: i32, rh: u32) -> (String, String) {
    let sign = if temp < 0 { "-" } else { "" };
    let t = format!("{sign}{}.{}", temp.abs() / 10, temp.abs() % 10);
    (t, ((rh + 5) / 10).min(100).to_string())
}

fn climate_now(s: &mut Sim) -> (String, String) {
    (s.get(3, 8), s.get(3, 7))
}

fn wait_for_climate(s: &mut Sim, temp: i32, rh: u32, limit: u64) {
    wait_for_climate_or(s, temp, rh, limit, "reading not reported");
}

fn wait_for_climate_or(s: &mut Sim, temp: i32, rh: u32, limit: u64, failure: &str) {
    let want = expected(temp, rh);
    let mut now = (String::new(), String::new());
    let t0 = s.now_ms();
    while s.now_ms() - t0 < limit {
        now = climate_now(s);
        if now == want {
            eprintln!("climate {want:?} after {} ms", s.now_ms() - t0);
            return;
        }
        s.run(100);
    }
    panic!("{failure} (3:8 {}, 3:7 {})", now.0, now.1);
}

fn climate_state(s: &mut Sim) -> (bool, bool) {
    let (t, h) = climate_now(s);
    let mask: u32 = s.get(91, 3).parse().unwrap();
    (t == NONE && h == NONE, mask & 8 != 0)
}

fn wait_for_climate_fault(s: &mut Sim, active: bool, limit: u64) {
    let t0 = s.now_ms();
    let mut st = (false, false);
    while s.now_ms() - t0 < limit {
        st = climate_state(s);
        if st == (active, active) {
            eprintln!("climate fault={active} after {} ms", s.now_ms() - t0);
            return;
        }
        s.run(100);
    }
    assert!(!active || st.0, "reading kept after the sensor went silent");
    assert!(active || !st.0, "reading not reported");
    panic!("91:3 bit 3 is {}", st.1);
}

fn climate_stays(s: &mut Sim, null: bool, fault: bool, duration: u64, failure: &str) {
    let t0 = s.now_ms();
    while s.now_ms() - t0 < duration {
        assert_eq!(climate_state(s), (null, fault), "{failure}");
        s.run(100);
    }
}

#[test]
fn air_telemetry_carries_temperature_and_humidity() {
    let mut s = slot_with_host();
    s.b.sht3x.as_ref().unwrap().borrow_mut().temp_deci_c = 234;
    s.b.sht3x.as_ref().unwrap().borrow_mut().rh_permille = 456;
    s.establish();
    wait_for_climate(&mut s, 234, 456, 5000);
    s.b.sht3x.as_ref().unwrap().borrow_mut().temp_deci_c = -57;
    s.b.sht3x.as_ref().unwrap().borrow_mut().rh_permille = 801;
    wait_for_climate(&mut s, -57, 801, 4000);
    let th = s.b.sht3x.as_ref().unwrap().borrow();
    assert_eq!(th.start_commands, 1, "unexpected start count");
    assert_eq!(th.unknown_commands, 0, "unknown command");
}

#[test]
fn corrupt_frames_are_never_reported() {
    let mut s = slot_with_host();
    s.b.sht3x.as_ref().unwrap().borrow_mut().temp_deci_c = 234;
    s.establish();
    wait_for_climate(&mut s, 234, 400, 5000);
    let before = s.b.sht3x.as_ref().unwrap().borrow().frames_read;
    {
        let mut th = s.b.sht3x.as_ref().unwrap().borrow_mut();
        th.corrupt_crc = true;
        th.temp_deci_c = 300;
        th.rh_permille = 500;
    }
    let t0 = s.now_ms();
    while s.now_ms() - t0 < 3000 {
        let (t, h) = climate_now(&mut s);
        assert!(
            ["23.4", NONE].contains(&t.as_str()) && ["40", NONE].contains(&h.as_str()),
            "corrupt reading reported ({t}, {h})"
        );
        s.run(100);
    }
    assert!(
        s.b.sht3x.as_ref().unwrap().borrow().frames_read - before >= 3,
        "the sensor was not read while corrupt"
    );
}

#[test]
fn a_silent_sensor_is_reported_as_no_reading_and_as_a_fault() {
    let mut s = slot_with_clean_air();
    s.establish();
    wait_for_climate(&mut s, 215, 400, 5000);
    // A reading comes before the settings are restored and the fan starts;
    // the comparison needs a running fan.
    s.wait_for_clock(hz::LOWEST, 3000)
        .expect("the fan did not start");
    let clock = s.clock();
    s.b.sht3x.as_ref().unwrap().borrow_mut().silent = true;
    wait_for_climate_fault(&mut s, true, 8000);
    climate_stays(
        &mut s,
        true,
        true,
        1500,
        "the no-reading state did not hold",
    );
    assert_eq!(s.clock(), clock, "fan clock changed");
    s.b.sht3x.as_ref().unwrap().borrow_mut().silent = false;
    wait_for_climate_fault(&mut s, false, 6000);
    climate_stays(&mut s, false, false, 1500, "recovery did not hold");
}

#[test]
fn a_sensor_that_never_answers_is_a_fault_from_boot() {
    let mut s = slot_with_host();
    s.b.sht3x.as_ref().unwrap().borrow_mut().silent = true;
    s.establish();
    wait_for_climate_fault(&mut s, true, 8000);
    climate_stays(
        &mut s,
        true,
        true,
        1500,
        "the no-reading state did not hold",
    );
}

#[test]
fn measurement_is_restarted_after_the_sensor_loses_its_mode() {
    let mut s = slot_with_host();
    s.establish();
    wait_for_climate(&mut s, 215, 400, 5000);
    s.b.sht3x.as_ref().unwrap().borrow_mut().lose_mode();
    s.b.sht3x.as_ref().unwrap().borrow_mut().temp_deci_c = 250;
    wait_for_climate_or(&mut s, 250, 400, 10_000, "readings did not resume");
    assert_eq!(
        s.b.sht3x.as_ref().unwrap().borrow().start_commands,
        2,
        "unexpected start count"
    );
    // The part refuses a read while it has no result, and the driver starts
    // over after any bus error. A frame that fails its checksum is the
    // driver's other way to a restart, and the one the defect `th-no-restart` removes.
    {
        let mut th = s.b.sht3x.as_ref().unwrap().borrow_mut();
        th.corrupt_crc = true;
        th.temp_deci_c = 215;
    }
    let t0 = s.now_ms();
    while s.b.sht3x.as_ref().unwrap().borrow().start_commands == 2 {
        assert!(
            s.now_ms() - t0 < 10_000,
            "readings did not resume: no new start after bad frames"
        );
        s.run(100);
    }
    s.b.sht3x.as_ref().unwrap().borrow_mut().corrupt_crc = false;
    wait_for_climate_or(&mut s, 215, 400, 10_000, "readings did not resume");
    assert_eq!(
        s.b.sht3x.as_ref().unwrap().borrow().start_commands,
        3,
        "unexpected start count"
    );
}

#[test]
fn the_v17_counter_records_each_climate_bus_outage_once() {
    const COUNTER: usize = 0x0058;
    let mut s = slot_with_host();
    for (offset, byte) in 7u32.to_le_bytes().into_iter().enumerate() {
        s.b.ee.borrow_mut().poke(COUNTER + offset, byte);
    }
    s.establish();
    s.run(4000);
    assert_eq!(s.get(15, 9), "7");

    s.b.sht3x.as_ref().unwrap().borrow_mut().corrupt_crc = true;
    wait_for_climate_fault(&mut s, true, 8000);
    assert_eq!(s.get(15, 9), "7");
    s.b.sht3x.as_ref().unwrap().borrow_mut().corrupt_crc = false;
    wait_for_climate_fault(&mut s, false, 6000);

    for count in [8u32, 9] {
        s.b.sht3x.as_ref().unwrap().borrow_mut().silent = true;
        wait_for_climate_fault(&mut s, true, 8000);
        s.run(3000);
        assert_eq!(s.get(15, 9), count.to_string());
        s.b.sht3x.as_ref().unwrap().borrow_mut().silent = false;
        wait_for_climate_fault(&mut s, false, 6000);
    }

    let eeprom = s.b.ee.borrow();
    let writes: Vec<_> = eeprom
        .write_log
        .iter()
        .filter(|(addr, _)| *addr == COUNTER)
        .map(|(_, bytes)| bytes.as_slice())
        .collect();
    assert_eq!(writes, [&8u32.to_le_bytes()[..], &9u32.to_le_bytes()[..]]);
}
