//! Register observations on the STM32F412. Keep each original device in
//! its slot and forward its scheduling, reset and transfer callbacks.
use super::{Machine, ReservedUart};
use cortexsim_core::{
    f4::{
        dma::{FifoOp, Step},
        signals::HwEvent,
    },
    peripherals::Peripheral,
    system::System,
};
use std::{cell::Cell, rc::Rc};

pub(super) enum Access {
    Any(Rc<Cell<u64>>),
    GpioInput(Rc<Cell<u64>>),
    ReservedUart(Rc<ReservedUart>),
    HoldPll,
    Flash(Rc<Cell<Option<u8>>>),
}

struct Observed {
    device: Box<dyn Peripheral>,
    access: Access,
}

/// RefCell::replace needs a temporary value while transferring the device.
struct Vacant;
impl Peripheral for Vacant {
    fn read(&mut self, _: &System, _: u32) -> u32 {
        unreachable!()
    }
    fn write(&mut self, _: &System, _: u32, _: u32) {
        unreachable!()
    }
}

pub(super) fn attach(m: &Machine, base: u32, access: Access) {
    let bus = m.mcu.sys.p.bus.borrow();
    let slot = bus.get(base).expect("STM32F412 peripheral");
    assert_eq!(slot.start, base);
    let device = slot.peripheral.replace(Box::new(Vacant));
    slot.peripheral
        .replace(Box::new(Observed { device, access }));
}

impl Observed {
    fn read_register(&mut self, offset: u32, get: impl FnOnce(&mut dyn Peripheral) -> u32) -> u32 {
        match (&self.access, offset) {
            (Access::Any(count), _) | (Access::GpioInput(count), 0x10) => {
                count.set(count.get() + 1);
                get(self.device.as_mut())
            }
            (Access::ReservedUart(uart), 0x20) => {
                uart.reads_20.set(uart.reads_20.get() + 1);
                0
            }
            (Access::ReservedUart(uart), offset) => {
                if let Some(word) = uart.word(offset) {
                    word.reads.set(word.reads.get() + 1);
                    return word.value.get();
                }
                get(self.device.as_mut())
            }
            (Access::HoldPll, 0x08) => (get(self.device.as_mut()) & !0x0c) | 0x08,
            _ => get(self.device.as_mut()),
        }
    }
}

impl Peripheral for Observed {
    fn read(&mut self, sys: &System, offset: u32) -> u32 {
        self.read_register(offset, |device| device.read(sys, offset))
    }
    fn read_sized(&mut self, sys: &System, offset: u32, size: u8) -> u32 {
        self.read_register(offset, |device| device.read_sized(sys, offset, size))
    }
    fn write(&mut self, sys: &System, offset: u32, value: u32) {
        self.write_sized(sys, offset, 4, value);
    }
    fn write_sized(&mut self, sys: &System, offset: u32, size: u8, value: u32) {
        match (&self.access, offset, size) {
            (Access::Any(count), _, _) => count.set(count.get() + 1),
            (Access::ReservedUart(uart), offset, 4) => {
                if let Some(word) = uart.word(offset) {
                    word.writes.set(word.writes.get() + 1);
                    word.value.set(value);
                    return;
                }
            }
            _ => {}
        }
        let erase =
            matches!(self.access, Access::Flash(_)) && offset == 0x10 && value & (1 << 16) != 0;
        let requests = || sys.p.f4.flash_erase_req.borrow().len();
        let before = erase.then(requests);
        self.device.write_sized(sys, offset, size, value);
        if let Some(n) = before {
            assert_eq!(requests(), n + 1, "erase rejected or mass erase requested");
        }
    }
    fn peek(&self, offset: u32) -> Option<u32> {
        self.device.peek(offset)
    }
    fn plain_word_write(&self) -> bool {
        self.device.plain_word_write()
    }
    fn schedules(&self) -> bool {
        self.device.schedules()
    }
    fn is_enabled(&self) -> bool {
        self.device.is_enabled()
    }
    fn next_event(&self, sys: &System) -> Option<u64> {
        self.device.next_event(sys)
    }
    fn service(&mut self, sys: &System, now: u64) {
        self.device.service(sys, now)
    }
    fn shift_time(&mut self, cycles: u64) {
        self.device.shift_time(cycles)
    }
    fn reset_model(&mut self, sys: &System) {
        self.device.reset_model(sys)
    }
    fn system_reset(&mut self, sys: &System) {
        self.device.system_reset(sys)
    }
    fn hw_event(&mut self, sys: &System, cycle: u64, event: HwEvent) {
        self.device.hw_event(sys, cycle, event)
    }
    fn rx_byte(&mut self, sys: &System, byte: u8) {
        self.device.rx_byte(sys, byte)
    }
    fn rcc_fail_hse(&mut self, sys: &System) -> bool {
        self.device.rcc_fail_hse(sys)
    }
    fn rcc_wake_from_stop(&mut self, sys: &System) {
        self.device.rcc_wake_from_stop(sys)
    }
    fn pwm_duty(&self, channel: u32) -> Option<u32> {
        self.device.pwm_duty(channel)
    }
    fn dma_done(&mut self, sys: &System, stream: usize) {
        self.device.dma_done(sys, stream)
    }
    fn dma_fifo_done(&mut self, sys: &System, op: FifoOp, value: u32) {
        self.device.dma_fifo_done(sys, op, value)
    }
    fn dma_step(&mut self, sys: &System, requests: u32) -> Option<Step> {
        self.device.dma_step(sys, requests)
    }
    fn flash_store(&mut self, sys: &System, addr: u32, size: u32, value: u32, cells: &[Cell<u8>]) {
        if let Access::Flash(request) = &self.access {
            assert_eq!(size, 1, "expected byte programming");
            assert!(request.replace(Some(value as u8)).is_none());
        }
        self.device.flash_store(sys, addr, size, value, cells)
    }
}
