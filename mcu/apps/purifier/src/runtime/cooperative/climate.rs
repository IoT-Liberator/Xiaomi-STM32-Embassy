//! Nonblocking SHT4x single-shot transactions on the declared climate bus.
use super::BOARD;
use super::registers::{init_i2c, read, write};
use drv_sht4x::{FRAME_LEN, MEASURE};
use purifier::{Appliance, Numeric};

const START: u32 = 1 << 13;
const AUTO_END: u32 = 1 << 25;
const NACK: u32 = 1 << 4;
const STOP: u32 = 1 << 5;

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
        let (route, _) = BOARD.resources.climate?;
        init_i2c(route.setup, route.pads);
        Some(Self {
            phase: Phase::Start,
            next: 0,
            frame: [0; FRAME_LEN],
        })
    }

    pub fn step(&mut self, now: u64, controller: &mut Appliance<Numeric>) {
        let Some((route, acquisition)) = BOARD.resources.climate else {
            return;
        };
        let base = route.setup.base;
        let address = u32::from(route.address) << 1;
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
                self.next = now + u64::from(acquisition.delay_ms());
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
                controller.environment(acquisition.decode(&self.frame).ok().map(|pair| {
                    let r = BOARD
                        .sht4x_publication
                        .expect("SHT4x output precision")
                        .project(pair);
                    purifier_profiles::numeric::factory_climate(r.temp_decic, r.rh_permille)
                }));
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
