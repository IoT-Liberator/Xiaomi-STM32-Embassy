//! ZA5 single-shot SHT3x access on the simulated STM32F030C8 I2C2 (RM0360 §22).
//! The peer supplies either an immediately ready frame or a NACK. The probe
//! does not model sensor conversion time, physical pull-ups or bus contention.

use crate::registers::{GPIO_B, RCC, alternate_function, read, update, write};
use fan::{Climate, Fan};
use fan_boards::ZA5;
use smartmi_f0_board::Pin;

const I2C2: u32 = 0x4000_5800;
const CR2: u32 = I2C2 + 0x04;
const TIMINGR: u32 = I2C2 + 0x10;
const ISR: u32 = I2C2 + 0x18;
const ICR: u32 = I2C2 + 0x1c;
const RXDR: u32 = I2C2 + 0x24;
const TXDR: u32 = I2C2 + 0x28;

const READ: u32 = 1 << 10;
const START: u32 = 1 << 13;
const AUTOEND: u32 = 1 << 25;
const TXIS: u32 = 1 << 1;
const RXNE: u32 = 1 << 2;
const NACKF: u32 = 1 << 4;
const STOPF: u32 = 1 << 5;

pub fn sample(fan: &mut Fan) {
    if fan.model() == ZA5.model() {
        configure();
        fan.observe_climate(measurement());
    }
}

fn configure() {
    let bus = ZA5.main_i2c;
    let Some((2, af)) = bus.peripheral else {
        panic!()
    };
    update(RCC + 0x14, 0, 1 << 18); // GPIOB
    for pin in [bus.scl, bus.sda] {
        let Pin::Pb(index) = pin else { panic!() };
        update(GPIO_B + 4, 0, 1 << index); // open drain before selecting AF
        alternate_function(pin, af);
    }

    update(RCC + 0x1c, 0, 1 << 22); // I2C2
    if read(I2C2) & 1 == 0 {
        // Synthetic 100 kHz bus: (59 + 60) × 4 + 4 synchronization clocks
        // per period at 48 MHz in CortexSim. The stock timing is unknown.
        write(TIMINGR, 0x30a5_3a3b);
        write(I2C2, 1);
    }
}

fn measurement() -> Option<Climate> {
    for &address in ZA5.main_i2c.addresses {
        if !matches!(address, 0x44 | 0x45) {
            continue; // the EEPROM shares this bus
        }
        let target = u32::from(address) << 1 | START | AUTOEND;
        write(CR2, target | 2 << 16);
        if !ready(TXIS) {
            continue; // address NACK: try the other SHT3x address
        }
        write(TXDR, 0x24);
        if !ready(TXIS) {
            return None;
        }
        write(TXDR, 0x00);
        if !stopped() {
            return None;
        }

        let mut frame = [0; drv_sht3x::FRAME_LEN];
        write(CR2, target | READ | (frame.len() as u32) << 16);
        for byte in &mut frame {
            if !ready(RXNE) {
                return None;
            }
            *byte = read(RXDR) as u8;
        }
        if !stopped() {
            return None;
        }
        let reading = drv_sht3x::decode(&frame).ok()?;
        return Climate::new(reading.temp_decic, (reading.rh_permille / 10) as u8);
    }
    None
}

// AUTOEND terminates both a completed transfer and a NACK. Wait for the
// peripheral to release the bus before starting another transaction.
fn stopped() -> bool {
    while read(ISR) & STOPF == 0 {}
    let accepted = read(ISR) & NACKF == 0;
    write(ICR, NACKF | STOPF);
    accepted
}

fn ready(flag: u32) -> bool {
    loop {
        let status = read(ISR);
        if status & flag != 0 {
            return true;
        }
        if status & NACKF != 0 {
            stopped();
            return false;
        }
    }
}
