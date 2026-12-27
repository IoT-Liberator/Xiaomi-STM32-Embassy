//! Optional CA4 climate sample on the simulated open-drain GPIO pair.
//! The peer is immediately ready or NACKs. Edges have instruction ordering
//! only, with no conversion delay, clock stretching or measured bus timing.

use crate::registers::{GPIO_B, MAILBOX, RCC, read, update, write};
use humidifier_boards::CA4;
use smartmi_f0_board::Pin;

const REQUEST: u32 = MAILBOX + 0x70;
const IDR: u32 = GPIO_B + 0x10;
const BSRR: u32 = GPIO_B + 0x18;
const BUS: smartmi_f0_board::I2cBus = CA4.climate_and_eeprom;
const SCL: u32 = mask(BUS.scl);
const SDA: u32 = mask(BUS.sda);

const fn mask(pin: Pin) -> u32 {
    let Pin::Pb(index) = pin else { panic!() };
    1 << index
}

pub fn reset() {
    write(REQUEST, 0);
}

pub fn requested() -> bool {
    let armed = read(REQUEST) == 1;
    reset();
    armed
}

pub fn frame() -> Option<[u8; drv_sht3x::FRAME_LEN]> {
    update(RCC + 0x14, 0, 1 << 18); // GPIOB
    update(GPIO_B + 4, 0, SCL | SDA);
    write(BSRR, SCL | SDA); // release both before selecting output mode
    for line in [SCL, SDA] {
        let shift = line.trailing_zeros() * 2;
        update(GPIO_B, 3 << shift, 1 << shift);
    }

    // Only the SHT3x single-shot command. Never probe the shared EEPROM.
    let address = drv_sht3x::ADDRESS << 1;
    start();
    let accepted = send(address) && send(0x2c) && send(0x06);
    stop();
    if !accepted {
        return None;
    }
    start();
    if !send(address | 1) {
        stop();
        return None;
    }
    let mut bytes = [0; drv_sht3x::FRAME_LEN];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = receive(index == drv_sht3x::FRAME_LEN - 1);
    }
    stop();
    Some(bytes)
}

fn start() {
    write(BSRR, SDA << 16);
    write(BSRR, SCL << 16);
}

fn stop() {
    write(BSRR, SDA << 16);
    write(BSRR, SCL);
    write(BSRR, SDA);
}

// SDA changes while SCL is low. A one releases the line for the pull-up
// or the peer. Read the actual level while the clock is high.
fn clock(release: bool) -> bool {
    write(BSRR, if release { SDA } else { SDA << 16 });
    write(BSRR, SCL);
    let high = read(IDR) & SDA != 0;
    write(BSRR, SCL << 16);
    high
}

fn send(byte: u8) -> bool {
    for shift in (0..8).rev() {
        clock(byte & (1 << shift) != 0);
    }
    !clock(true) // peer ACK
}

fn receive(last: bool) -> u8 {
    let mut byte = 0;
    for _ in 0..8 {
        byte = (byte << 1) | u8::from(clock(true));
    }
    clock(last); // ACK all but the last byte
    byte
}
