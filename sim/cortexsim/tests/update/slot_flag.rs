//! The 3H's image description in service 91 and the stock update path (`down update_fw`:
//! stop, flag, reset).

use crate::harness::is_version;
use crate::harness::{
    image::{slot_with_clean_air, slot_with_host},
    profile::{hz, FIRST_START_MS},
    sim::{MiioLink, Sim},
};

// mcu/boards/purifier-boards/src/boot/update_entry.rs.
const FLAG: u32 = 0x0800_8000;
const SECTOR2_END: u32 = 0x0800_BFFF;
const FLASH_STATUS: u32 = 0x4002_3C0C;
const FLASH_CONTROL: u32 = 0x4002_3C10;
const FLASH_BUSY: u32 = 1 << 16;
// Reference for a 16 KiB STM32F412 sector at PSIZE x8, independent of the simulator.
const X8_ERASE_MS: u64 = 400;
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

/// Change only the synthetic signature metadata on a packed image. The
/// transfer CRC covers that metadata. Authentication belongs to the ESP32.
pub fn slot_metadata_cannot_change_the_running_version() {
    let mut image = crate::harness::image::file().expect("packed slot");
    let base = 0x0800_c000;
    let length = image.len() as u32;
    assert_eq!(slot_image::word(&image, 4), length);
    let mut plain = slot_with_host();
    plain.establish();
    let running = plain.get(91, 5);
    if let (Ok(version), Ok(build)) = (std::env::var("SIM_VERSION"), std::env::var("SIM_BUILD")) {
        let build = u32::from_str_radix(&build, 16).unwrap_or(0);
        assert_eq!(running, format!("\"{version}+{build:08x}\""));
    }
    let (version, build) = running.trim_matches('"').split_once('+').unwrap();
    let version = version
        .split('.')
        .map(|v| v.parse::<u16>().unwrap())
        .collect::<Vec<_>>();
    let build = u32::from_str_radix(build, 16).unwrap();
    let wire = format!(
        "mcu_version {:02}{:02}",
        version[1].min(99),
        version[2].min(99)
    );
    let identity = |s: &mut crate::harness::sim::Sim, crc| {
        assert_eq!(s.get(91, 4), format!("\"{length},{crc:08x}\""));
        assert_eq!(s.get(91, 5), running);
        assert!(s.b.host.lines_since("mcu_version ", 0).contains(&wire));
    };
    identity(&mut plain, crate::harness::crc32(&image[8..]));
    for matching in [true, false] {
        image[8..16].copy_from_slice(b"MSIG\x01\x00\x01\x01");
        let fields = if matching {
            (&version[..], build)
        } else {
            (&[2, 3, 4][..], 0xabcd)
        };
        let (pairs, rest) = image[16..22].as_chunks_mut::<2>();
        assert!(rest.is_empty());
        for (pair, n) in pairs.iter_mut().zip(fields.0) {
            pair.copy_from_slice(&n.to_le_bytes());
        }
        image[22..24].fill(0);
        image[24..28].copy_from_slice(&fields.1.to_le_bytes());
        image[28..32].copy_from_slice(&length.to_le_bytes());
        let crc = crate::harness::crc32(&image[8..]);
        image[..4].copy_from_slice(&crc.to_le_bytes());
        let layout = purifier_profiles::Target::Buffered(purifier_profiles::BufferedModel::Mb3)
            .memory()
            .slot();
        slot_image::verify(&image, &layout).unwrap();
        // Independent V1 fixture. Only the radio interprets distribution metadata.
        assert_eq!(&image[8..16], b"MSIG\x01\x00\x01\x01");
        let half = |n: usize| u16::from_le_bytes([image[n], image[n + 1]]);
        let word = |n: usize| u32::from_le_bytes(image[n..n + 4].try_into().unwrap());
        assert_eq!([half(16), half(18), half(20)], fields.0);
        assert_eq!(word(24), fields.1);
        assert_eq!(word(28), length);
        let mut s = slot_with_host();
        for (i, &b) in image[..32].iter().enumerate() {
            s.write8(base + i as u32, b);
        }
        s.establish();
        identity(&mut s, crc);
    }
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
    // A counted attempt (record word for one, boot/call_record.rs): only a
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
    let erase_ms = X8_ERASE_MS;
    assert!(
        flagged >= 400 + erase_ms,
        "hand-over before standstill ({flagged} ms after the stop)"
    );
    let answered = s.now_ms();
    s.run(1000);
    let lines = s.b.host.lines_since("", answered);
    let all = s.b.host.lines_since("", asked);
    assert!(
        lines.is_empty(),
        "the application spoke after update_fw: {lines:?} ({answered} ms; all since the request: {all:?})"
    );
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
    let erase_ms = X8_ERASE_MS;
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
    let erase_ms = X8_ERASE_MS;
    s.run(800 + erase_ms);
    assert_eq!(
        s.read8(FLAG),
        1,
        "standstill ignored until the host timeout"
    );
}

fn start_flag_erase(s: &mut Sim) {
    s.establish();
    s.run(2000);
    s.b.host.poll_update = true;
    for _ in 0..2000 {
        s.run(1);
        if s.read32(FLASH_STATUS) & FLASH_BUSY != 0 {
            return;
        }
    }
    panic!("no flag sector erase within 2 s of update_fw");
}

pub fn the_flag_erase_uses_x8_and_takes_400_ms() {
    let mut s = slot_with_host();
    s.write8(FLAG, 0);
    start_flag_erase(&mut s);
    assert_eq!((s.read32(FLASH_CONTROL) >> 8) & 3, 0, "PSIZE x8");

    for elapsed in 1..=X8_ERASE_MS + 1 {
        s.run(1);
        if s.read32(FLASH_STATUS) & FLASH_BUSY == 0 {
            assert!(
                (X8_ERASE_MS - 1..=X8_ERASE_MS + 1).contains(&elapsed),
                "erase busy for {elapsed} ms"
            );
            return;
        }
    }
    panic!("flag sector erase still busy after the maximum observed x8 duration");
}

fn interrupted_flag_sector(behavior: cortexsim_core::mcu::TornErase) -> Vec<u32> {
    let mut s = slot_with_host();
    s.b.mcu.torn_erase = behavior;
    const SECTOR_BYTES: usize = (SECTOR2_END + 1 - FLAG) as usize;
    s.b.mcu.load(&[0xA5; SECTOR_BYTES], FLAG);
    start_flag_erase(&mut s);
    s.run(100);
    assert_ne!(s.read32(FLASH_STATUS) & FLASH_BUSY, 0);
    s.b.pin_reset();
    assert_eq!(s.b.mcu.torn_erases, 1);
    let read = |s: &Sim| {
        (FLAG..=SECTOR2_END)
            .step_by(4)
            .map(|address| s.read32(address))
            .collect::<Vec<_>>()
    };
    let words = read(&s);
    // Without a loader, the core remains halted after NRST.
    s.run(1500);
    assert_eq!(
        s.b.reset_log
            .iter()
            .map(|reset| reset.1)
            .collect::<Vec<_>>(),
        ["NRST"]
    );
    assert_eq!(read(&s), words, "flash changed after NRST");
    words
}

pub fn reset_during_the_erase_tears_only_the_start_of_the_sector() {
    let words = interrupted_flag_sector(cortexsim_core::mcu::TornErase::Progress);
    // A quarter of a 400 ms erase, from the sector start.
    let erased = words.iter().filter(|&&word| word == u32::MAX).count();
    assert!((0x3F0..=0x410).contains(&erased), "{erased} words erased");
    assert_eq!(words[0], u32::MAX, "flag erased, never programmed");
    assert_eq!(words.last(), Some(&0xA5A5_A5A5), "end of sector untouched");
}

pub fn an_untouched_torn_erase_preserves_the_sector() {
    let words = interrupted_flag_sector(cortexsim_core::mcu::TornErase::Untouched);
    assert!(words.iter().all(|&word| word == 0xA5A5_A5A5));
}
