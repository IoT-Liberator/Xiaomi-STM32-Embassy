//! Nonblocking SHT4x single-shot transactions on the declared climate bus.
use super::BOARD;
use super::registers::{init_i2c, read, write};
use drv_sht4x::{Conversion, FRAME_LEN, MEASURE};
use purifier::{Appliance, Numeric};
use stm32f0_wiring::I2cSetup;

const ROUTE: Option<(I2cSetup, u32)> = match BOARD.pins.climate {
    Some(route) => Some((
        I2cSetup::resolve(
            BOARD.clocks,
            route.instance,
            route.scl,
            route.sda,
            route.pin_mux,
        ),
        (route.address as u32) << 1,
    )),
    None => None,
};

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
    next: u64,
    frame: [u8; FRAME_LEN],
}

impl Sensor {
    pub fn new() -> Option<Self> {
        let (setup, _) = ROUTE?;
        init_i2c(setup);
        Some(Self {
            phase: Phase::Start,
            next: 0,
            frame: [0; FRAME_LEN],
        })
    }

    pub fn step(&mut self, now: u64, controller: &mut Appliance<Numeric>) {
        let Some((setup, address)) = ROUTE else {
            return;
        };
        let base = setup.base;
        let flags = read(base + 0x18);
        if flags & NACK != 0
            || (!matches!(self.phase, Phase::Start | Phase::Wait) && now >= self.next)
        {
            controller.environment(None);
            write(base, 0);
            write(base + 0x1c, STOP | NACK);
            write(base, 1);
            self.phase = Phase::Start;
            self.next = now + 1000;
            return;
        }
        match self.phase {
            Phase::Start if now >= self.next => {
                write(base + 4, address | START | AUTO_END | (1 << 16));
                self.phase = Phase::Command;
                self.next = now + 10;
            }
            Phase::Command if flags & 2 != 0 => {
                write(base + 0x28, u32::from(MEASURE));
                self.phase = Phase::Stop;
            }
            Phase::Stop if flags & STOP != 0 => {
                write(base + 0x1c, STOP);
                self.next = now + u64::from(CONVERSION.delay_ms());
                self.phase = Phase::Wait;
            }
            Phase::Wait if now >= self.next => {
                write(
                    base + 4,
                    address | START | AUTO_END | (1 << 10) | ((FRAME_LEN as u32) << 16),
                );
                self.phase = Phase::Receive(0);
                self.next = now + 10;
            }
            Phase::Receive(FRAME_LEN) if flags & STOP != 0 => {
                write(base + 0x1c, STOP);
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
                self.frame[i] = read(base + 0x24) as u8;
                self.phase = Phase::Receive(i + 1);
            }
            _ => {}
        }
    }
}
