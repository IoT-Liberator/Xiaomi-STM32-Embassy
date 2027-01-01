//! ZA5 single-shot SHT3x access on the simulated STM32F030C8 I2C2 (RM0360 §22).
//! The peer supplies either an immediately ready frame or a NACK. The probe
//! does not model sensor conversion time, physical pull-ups or bus contention.

use crate::registers::{GPIO_B, RCC, alternate_function, read, update, write};
use fan::{Climate, Fan};
use stm32f0_wiring::{Clocks, I2cBus, I2cRole, Pin, standard_i2c_timing};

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
    let board = fan.product().board;
    let mut addresses = board.main_i2c.addresses_for(I2cRole::Sht3xProbe).peekable();
    if addresses.peek().is_some() {
        configure(board.main_i2c, &board.clocks);
        fan.observe_climate(measurement(addresses));
    }
}

fn configure(bus: I2cBus, clocks: &Clocks) {
    let Some((instance @ 2, af)) = bus.peripheral else {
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
        // Standard mode for the synthetic peer. Physical bus timing is unknown.
        write(TIMINGR, standard_i2c_timing(*clocks, instance));
        write(I2C2, 1);
    }
}

fn measurement(addresses: impl Iterator<Item = u8>) -> Option<Climate> {
    for address in addresses {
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
