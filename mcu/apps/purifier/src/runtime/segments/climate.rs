//! Nonblocking SHT4x single-shot transactions on the 4 Lite's I2C2.
use super::BOARD;
use super::registers::{RCC, open_drain, read, update, write};
use drv_sht4x::{Conversion, FRAME_LEN, MEASURE};
use purifier::{Appliance, Numeric};
use purifier_boards::ClimateBus;
const BUS: u32 = 0x40005800;
const START: u32 = 1 << 13;
const AUTO_END: u32 = 1 << 25;
const NACK: u32 = 1 << 4;
const STOP: u32 = 1 << 5;
const CONVERSION: Conversion = Conversion::WholePercent;

enum Phase {
    Start,
    Command,
    Stop,
    Wait,
    Receive(usize),
}
pub struct Sensor {
    phase: Phase,
    address: u32,
    next: u64,
    frame: [u8; FRAME_LEN],
}

impl Sensor {
    pub fn new(route: ClimateBus) -> Self {
        open_drain(route.scl);
        open_drain(route.sda);
        update(RCC + 0x1c, 0, 1 << 22);
        // Nominal 100 kHz in the selected clock domain.
        write(
            BUS + 0x10,
            const { stm32f0_wiring::standard_i2c_timing(BOARD.clocks, 2) },
        );
        write(BUS, 1);
        Self {
            phase: Phase::Start,
            address: u32::from(route.address) << 1,
            next: 0,
            frame: [0; FRAME_LEN],
        }
    }

    pub fn step(&mut self, now: u64, controller: &mut Appliance<Numeric>) {
        let flags = read(BUS + 0x18);
        if flags & NACK != 0
            || (!matches!(self.phase, Phase::Start | Phase::Wait) && now >= self.next)
        {
            controller.environment(None);
            write(BUS, 0);
            write(BUS + 0x1c, STOP | NACK);
            write(BUS, 1);
            self.phase = Phase::Start;
            self.next = now + 1000;
            return;
        }
        match self.phase {
            Phase::Start if now >= self.next => {
                write(BUS + 4, self.address | START | AUTO_END | (1 << 16));
                self.phase = Phase::Command;
                self.next = now + 10;
            }
            Phase::Command if flags & 2 != 0 => {
                write(BUS + 0x28, u32::from(MEASURE));
                self.phase = Phase::Stop;
            }
            Phase::Stop if flags & STOP != 0 => {
                write(BUS + 0x1c, STOP);
                self.next = now + u64::from(CONVERSION.delay_ms());
                self.phase = Phase::Wait;
            }
            Phase::Wait if now >= self.next => {
                write(
                    BUS + 4,
                    self.address | START | AUTO_END | (1 << 10) | ((FRAME_LEN as u32) << 16),
                );
                self.phase = Phase::Receive(0);
                self.next = now + 10;
            }
            Phase::Receive(FRAME_LEN) if flags & STOP != 0 => {
                write(BUS + 0x1c, STOP);
                controller.environment(
                    CONVERSION
                        .decode(&self.frame)
                        .ok()
                        .map(|r| (r.temp_decic / 10, (r.rh_permille / 10) as u8)),
                );
                self.phase = Phase::Start;
                self.next = now + 1000;
            }
            Phase::Receive(i) if i < FRAME_LEN && flags & 4 != 0 => {
                self.frame[i] = read(BUS + 0x24) as u8;
                self.phase = Phase::Receive(i + 1);
            }
            _ => {}
        }
    }
}
