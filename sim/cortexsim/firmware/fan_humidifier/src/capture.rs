//! Optional input-only observation on the simulator. The counter and its
//! prescaler are diagnostic choices. No frequency denotes a physical RPM,
//! a healthy motor or a fault. Only the test peer can request capture.
use crate::registers::{MAILBOX, RCC, alternate_function, read, update, write};
use fan_boards::TimerChannel;

const ARM: u32 = MAILBOX + 0x78;
const SAMPLES: u32 = MAILBOX + 0x7c;
const STAMP: u32 = MAILBOX + 0x80;
const OVERRUNS: u32 = MAILBOX + 0x84;
const TIM15: u32 = 0x4001_4000;
const SR: u32 = TIM15 + 0x10;
const CC2IF: u32 = 1 << 2;
const CC2OF: u32 = 1 << 10;

pub struct Capture {
    channel: Option<TimerChannel>,
    active: bool,
    prescaler: u16,
}

impl Capture {
    pub fn new(channel: Option<TimerChannel>, prescaler: u16) -> Self {
        for word in [ARM, SAMPLES, STAMP, OVERRUNS] {
            write(word, 0);
        }
        Self {
            channel,
            active: false,
            prescaler,
        }
    }

    pub fn poll(&mut self) {
        let request = read(ARM);
        if request != 0 {
            write(ARM, 0);
            if request == 1
                && !self.active
                && let Some(input) = self.channel
            {
                assert!(input.timer == 15 && input.channel == 2);
                alternate_function(input.pin, input.alternate_function);
                update(RCC + 0x18, 0, 1 << 16);
                write(TIM15 + 0x28, u32::from(self.prescaler));
                write(TIM15 + 0x14, 1); // load prescaler
                write(SR, 0);
                write(TIM15 + 0x18, 1 << 8); // CH2 takes TI2 directly
                write(TIM15 + 0x20, 1 << 4); // CC2E, rising
                write(TIM15, 1);
                self.active = true;
            }
        }
        if !self.active {
            return;
        }
        let status = read(SR);
        if status & CC2IF != 0 {
            // Reading CCR2 acknowledges CC2IF.
            write(STAMP, read(TIM15 + 0x38));
            write(SAMPLES, read(SAMPLES).wrapping_add(1));
        }
        if status & CC2OF != 0 {
            write(SR, !CC2OF);
            write(OVERRUNS, read(OVERRUNS).wrapping_add(1));
        }
    }
}
