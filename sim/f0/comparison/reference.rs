//! Execute the reference application from its own vectors. Only the caller
//! has access to the image source and the expected replies. A trace collected
//! past an unmodelled access is diagnostic, even if all the replies match.

use crate::trace::{Response, Trace};
use cortexsim_core::{
    chip::STM32F030C8,
    f4::I2cDevice,
    mcu::{Mcu, Stop},
    system::System,
};
use std::{cell::RefCell, rc::Rc};

const FLASH: u32 = 0x0800_0000;
const APPLICATION: u32 = FLASH + 8192;
const USART1: u32 = 0x4001_3800;
const NS_PER_MS: u64 = 1_000_000;

pub(crate) fn run(image: &[u8], selector: u32, commands: &[&str]) -> Result<Trace, &'static str> {
    let mut mcu = Mcu::new(&STM32F030C8);
    let flash_size = STM32F030C8.flash_size as usize;
    if image.len() < 8 || image.len() > flash_size - (APPLICATION - FLASH) as usize {
        return Err("invalid application extent");
    }
    mcu.sys.strict.on.set(true);
    mcu.stop_on_strict = true;
    mcu.load(&vec![0xff; flash_size], FLASH);
    mcu.load(image, APPLICATION);
    connect(&mcu, selector)?;
    mcu.start_at_vector_table(APPLICATION);

    let mut trace = Trace::default();
    trace.stop = exchange(&mut mcu, commands, &mut trace).err();
    trace.strict_errors = mcu.sys.strict_errors();
    trace.gaps = crate::gaps::summarize(&mcu.sys.strict.errors.borrow());
    Ok(trace)
}

fn connect(mcu: &Mcu, selector: u32) -> Result<(), &'static str> {
    let sys = &mcu.sys;
    match selector {
        1 => {
            // The humidifier reads GPIOC before enabling its clock. Model a
            // handoff with IOPCEN already set. The loader itself is absent.
            const AHBENR: u32 = 0x4002_1014;
            let clocks = sys.p.read(sys, AHBENR, 4);
            sys.p.write(sys, AHBENR, 4, clocks | (1 << 19));
        }
        2..=4 | 8 | 9 => {
            let bus = &mut sys.p.f4.i2c_devs.borrow_mut()[2];
            bus.push((0x50, Rc::new(RefCell::new(Eeprom::erased()))));
            if matches!(selector, 4 | 9) {
                bus.push((0x44, Rc::new(RefCell::new(Climate::default()))));
            }
        }
        _ => return Err("unknown reference fixture"),
    }
    Ok(())
}

fn exchange(mcu: &mut Mcu, commands: &[&str], trace: &mut Trace) -> Result<(), &'static str> {
    // Startup can occupy 2.5 seconds before the first poll. Allow a
    // further one-second radio timeout per requested exchange.
    let deadline = (3000 + 1000 * commands.len() as u64) * NS_PER_MS;
    let sys = mcu.sys.clone();
    let mut pending: Option<(u64, Response)> = None;
    let mut line = Vec::new();
    while mcu.ns() < deadline {
        // Observe the UART every 100 us at the 48 MHz operating clock.
        match mcu.run_until(mcu.now() + 4800, &mut |_, _| Ok(None)) {
            Stop::Reached | Stop::Strict(_) => (),
            _ => return Err("reference execution stopped"),
        }
        if let Some((_, response)) = pending.take_if(|(due, _)| mcu.ns() >= *due) {
            let bytes = match &response {
                Response::Service(text) => text.bytes(),
                Response::Command(command) => command.bytes(),
            };
            sys.p.f4.uart_rx.borrow_mut()[1].extend(bytes.chain(*b"\r"));
            if !sys.p.rx_byte(&sys, USART1, 0) {
                return Err("reference receive path unavailable");
            }
            trace.sent(response);
        }
        for byte in sys.p.f4.uart_tx.borrow_mut()[1].drain(..) {
            if byte.byte != b'\r' {
                line.push(byte.byte);
                continue;
            }
            let incoming = String::from_utf8(std::mem::take(&mut line))
                .map_err(|_| "invalid reference line")?;
            if pending.is_some() {
                return Err("overlapping radio exchanges");
            }
            let response = trace.receive(incoming, commands, sys.strict_errors())?;
            if trace.complete(commands) {
                return Ok(());
            }
            pending = Some((mcu.ns() + 2 * NS_PER_MS, response));
        }
    }
    Err("reference radio timeout")
}

// Exercise a 16-bit address pointer and immediate byte writes. This models
// neither the physical capacity nor the device's page programming time.
struct Eeprom {
    bytes: Vec<u8>,
    address: u16,
    address_bytes: u8,
}

impl Eeprom {
    fn erased() -> Self {
        Self {
            bytes: vec![0xff; 1 << 16],
            address: 0,
            address_bytes: 0,
        }
    }
}

impl I2cDevice for Eeprom {
    fn start(&mut self, _: &System, read: bool) -> bool {
        if !read {
            self.address_bytes = 2;
        }
        true
    }

    fn write(&mut self, _: &System, byte: u8) -> bool {
        if self.address_bytes > 0 {
            self.address = (self.address << 8) | u16::from(byte);
            self.address_bytes -= 1;
        } else {
            self.bytes[self.address as usize] = byte;
            self.address = self.address.wrapping_add(1);
        }
        true
    }

    fn read(&mut self, _: &System) -> u8 {
        let byte = self.bytes[self.address as usize];
        self.address = self.address.wrapping_add(1);
        byte
    }

    fn stop(&mut self, _: &System) {}
}

#[derive(Default)]
struct Climate {
    command: Vec<u8>,
    index: usize,
}

impl I2cDevice for Climate {
    fn start(&mut self, _: &System, read: bool) -> bool {
        if read {
            self.index = 0;
            return self.command == [0x24, 0];
        }
        self.command.clear();
        true
    }

    fn write(&mut self, _: &System, byte: u8) -> bool {
        self.command.push(byte);
        true
    }

    fn read(&mut self, _: &System) -> u8 {
        // Synthetic SHT3x measurement, 20.625 °C and 59.376 % RH with CRCs.
        let sample = [0x60, 0x00, 0xd4, 0x98, 0x00, 0xfb];
        let byte = sample.get(self.index).copied().unwrap_or(0xff);
        self.index += 1;
        byte
    }

    fn stop(&mut self, _: &System) {}
}
