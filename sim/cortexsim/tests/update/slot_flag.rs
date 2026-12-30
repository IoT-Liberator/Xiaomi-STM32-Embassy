//! The 3H's image description in service 91 and the stock update path (`down update_fw`:
//! stop, flag, reset).

use crate::harness::is_version;
use crate::harness::{
    image::{slot_with_clean_air, slot_with_host},
    profile::{hz, FIRST_START_MS},
    sim::MiioLink,
};

// mcu/boards/purifier-boards/src/boot/update_entry.rs.
const FLAG: u32 = 0x0800_8000;
const SECTOR2_END: u32 = 0x0800_BFFF;
const OUTSIDE: [u32; 4] = [0x0800_0000, 0x0800_3FFC, 0x0800_4000, 0x0800_7FFF];

fn is_image(v: &str) -> bool {
    // "\d+,[0-9a-f]{8}"
    let Some(v) = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return false;
    };
    let Some((len, crc)) = v.split_once(',') else {
        return false;
    };
    !len.is_empty()
        && len.bytes().all(|b| b.is_ascii_digit())
        && crc.len() == 8
        && crc
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn the_running_image_is_described_on_service_91() {
    let mut s = slot_with_host();
    s.establish();
    let version = s.get(91, 5);
    assert!(is_version(&version), "91:5 is {version}");
    let image = s.get(91, 4);
    assert!(image == "-4004" || is_image(&image), "91:4 is {image}");
}

pub fn miio_update_fw_stops_the_fan_writes_only_the_flag_and_resets() {
    let mut s = slot_with_host();
    // The host answers every 10 ms in this test.
    s.b.opts.host_step_ms = 10;
    for a in OUTSIDE {
        s.write8(a, 0x5A);
    }
    s.write8(FLAG, 0x00);
    s.write8(0x0800_8001, 0x5A);
    s.write8(SECTOR2_END, 0x5A);
    let flash = firmware_scenarios::FlashSnapshot::capture(&s.b.mcu);
    s.establish();
    s.set(2, 5, "3");
    s.set(2, 4, "3");
    s.wait_for_clock(hz::MANUAL[2], FIRST_START_MS)
        .expect("fan did not reach level 3");
    s.run(2000);
    let writes = s.b.ee.borrow().data_writes;
    // A counted attempt (record word for one, retained_state/ram.rs): only a
    // verified flag clears it.
    s.write32(0x2003_FFF0, 0xB07A_01FE);
    s.b.host.poll_update = true;
    let asked = s.now_ms();
    s.wait_line("get_down", 1000, asked).unwrap();
    let mut stopped = None;
    for elapsed in (10..300).step_by(10) {
        s.run(10);
        if s.clock() == 0 {
            stopped = Some(elapsed);
            break;
        }
    }
    assert!(stopped.is_some(), "fan not stopped after update_fw");
    // The hand-over waits for the standstill (500 ms quiet), at most
    // MIIO_UPDATE_STOP_MAX_MS.
    let mut flagged = None;
    for elapsed in (10..1500).step_by(10) {
        s.run(10);
        if s.read8(FLAG) == 1 {
            flagged = Some(elapsed);
            break;
        }
    }
    let flagged = flagged.expect("flag byte not programmed");
    // The flag sector's erase comes after the
    // wait and must not stand in for it.
    let erase_ms = cortexsim_core::f4::flash::erase_us(2, 0) / 1000;
    assert!(
        flagged >= 400 + erase_ms,
        "hand-over before standstill ({flagged} ms after the stop)"
    );
    let answered = s.now_ms();
    s.run(1000);
    let lines = s.b.host.lines_since("", answered);
    let all = s.b.host.lines_since("", asked);
    assert!(lines.is_empty(), "the application spoke after update_fw: {lines:?} ({answered} ms; all since the request: {all:?})");
    assert_eq!(s.read8(FLAG), 1, "flag byte not programmed");
    for a in [0x0800_8001, SECTOR2_END] {
        assert_eq!(s.read8(a), 0xFF, "flag sector not erased");
    }
    for a in OUTSIDE {
        assert_eq!(s.read8(a), 0x5A, "flash outside the flag sector changed");
    }
    let flag_sector = FLAG..SECTOR2_END + 1;
    flash.check(&s.b.mcu, std::slice::from_ref(&flag_sector));
    assert_eq!(
        s.b.ee.borrow().data_writes,
        writes,
        "EEPROM writes during update"
    );
    s.reset_should_have_been_requested("no system reset after update_fw");
    assert_eq!(
        s.read32(0x2003_FFF0),
        0xB07A_00FF,
        "attempts not cleared after a verified flag"
    );
}

pub fn an_update_works_for_a_host_that_never_probed_service_91() {
    let mut s = slot_with_clean_air();
    s.write8(FLAG, 0x00);
    s.wait_line("get_down", 4000, 0).unwrap();
    s.wait_for_clock(hz::LOWEST, 3000)
        .expect("auto fan did not start");
    s.b.host.poll_update = true;
    // Erasing the flag sector takes up to 400 ms (16 KiB sector, x8).
    // 1500 ms is the budget without the erase (CortexSim's docs/SCENARIO_TIMING.md).
    let erase_ms = cortexsim_core::f4::flash::erase_us(2, 0) / 1000;
    s.run(1500 + erase_ms);
    assert_eq!(s.clock(), 0, "fan running after update_fw");
    assert_eq!(s.read8(FLAG), 1, "flag byte not programmed");
    s.reset_should_have_been_requested("no system reset after update_fw");
}

/// No more host bytes arrive after the stop. A fresh standstill must still
/// start the hand-over, without waiting for the one-second fallback.
pub fn the_stopped_fan_wakes_the_update_without_more_host_traffic() {
    let mut s = slot_with_clean_air();
    s.establish();
    s.wait_for_clock(hz::LOWEST, FIRST_START_MS).unwrap();
    s.run(1000);
    s.write8(FLAG, 0);
    s.b.host.poll_update = true;
    s.wait_for_clock(0, 1000).expect("no update stop");
    s.b.host.silent = true;
    s.b.set_stalled(true);
    let erase_ms = cortexsim_core::f4::flash::erase_us(2, 0) / 1000;
    s.run(800 + erase_ms);
    assert_eq!(
        s.read8(FLAG),
        1,
        "standstill ignored until the host timeout"
    );
}
