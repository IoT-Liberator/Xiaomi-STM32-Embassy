//! Accept an SHT3x frame from the simulated GPIO bus or the mailbox.
//! Other observations remain independent of climate acquisition.
use humidifier::{Humidifier, Observations};

use crate::registers::{MAILBOX, read, write};

pub fn sample(unit: &mut Humidifier) {
    let frame = if crate::ca4_bus::requested() {
        crate::ca4_bus::frame()
    } else {
        // Words are little-endian in the mailbox, bytes are in wire order.
        let [a, b, c, d] = read(MAILBOX + 0x10).to_le_bytes();
        let [e, f, ..] = read(MAILBOX + 0x14).to_le_bytes();
        Some([a, b, c, d, e, f])
    };
    let climate = frame.and_then(|bytes| drv_sht3x::decode(&bytes).ok());
    // An out-of-width word (e.g. u32::MAX) means no measurement.
    unit.observe(Observations {
        auxiliary: take_auxiliary(),
        fault_code: read(MAILBOX + 0x18).try_into().ok(),
        water_level: read(MAILBOX + 0x1c).try_into().ok(),
        actual_speed_rpm: read(MAILBOX + 0x20).try_into().ok(),
        temperature_tenths_celsius: climate.map(|r| r.temp_decic),
        relative_humidity_percent: climate.map(|r| (r.rh_permille / 10) as u8),
    });
}

fn take_auxiliary() -> Option<[u16; 3]> {
    let present = read(MAILBOX + 0x30);
    write(MAILBOX + 0x30, 0);
    if present != 1 {
        return None;
    }
    Some([
        read(MAILBOX + 0x34).try_into().ok()?,
        read(MAILBOX + 0x38).try_into().ok()?,
        read(MAILBOX + 0x3c).try_into().ok()?,
    ])
}
