//! The CA4 software I²C buses do not use the F030 I²C register model.
//! Inject the six SHT3x bytes and three independent observations. This does
//! not assign a device address to the unidentified water-level hardware.
use humidifier::{Humidifier, Observations};

use crate::registers::read;

pub fn sample(unit: &mut Humidifier) {
    // Words are little-endian in the mailbox, bytes are in wire order.
    let [a, b, c, d] = read(0x2000_0010).to_le_bytes();
    let [e, f, ..] = read(0x2000_0014).to_le_bytes();
    let climate = drv_sht3x::decode(&[a, b, c, d, e, f]).ok();
    // An out-of-width word (e.g. u32::MAX) means no measurement.
    unit.observe(Observations {
        fault_code: read(0x2000_0018).try_into().ok(),
        water_level: read(0x2000_001c).try_into().ok(),
        actual_speed_rpm: read(0x2000_0020).try_into().ok(),
        temperature_tenths_celsius: climate.map(|r| r.temp_decic),
        relative_humidity_percent: climate.map(|r| (r.rh_permille / 10) as u8),
    });
}
