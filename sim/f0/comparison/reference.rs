//! Execute the reference application from its own vectors. Only the caller
//! has access to the image source and the expected replies. A trace collected
//! past an unmodelled access is diagnostic, even if all the replies match.

use crate::scenarios::{self, Fixture};
use crate::trace::{Response, Trace};
use cortexsim_core::{
    chip::STM32F030C8,
    f0::tim::TimerBusMode,
    f4::I2cDevice,
    mcu::{Mcu, Stop},
    system::System,
};
use std::{cell::RefCell, rc::Rc};

const FLASH: u32 = 0x0800_0000;
const APPLICATION: u32 = FLASH + 8192;
const USART1: u32 = 0x4001_3800;
const NS_PER_MS: u64 = 1_000_000;

pub(crate) fn run(
    image: &[u8],
    selector: u32,
    fixture: Fixture,
    mode: TimerBusMode,
    commands: &[&str],
) -> Result<Trace, &'static str> {
    let mut mcu = Mcu::new(&STM32F030C8);
    let flash_size = STM32F030C8.flash_size as usize;
    if image.len() < 8 || image.len() > flash_size - (APPLICATION - FLASH) as usize {
        return Err("invalid application extent");
    }
    mcu.sys.strict.on.set(true);
    mcu.sys.p.f4.f0.timer_bus.set_mode(mode);
    mcu.stop_on_strict = true;
    mcu.load(&vec![0xff; flash_size], FLASH);
    mcu.load(image, APPLICATION);
    let mut sample = connect(&mcu, selector, fixture)?;
    mcu.start_at_vector_table(APPLICATION);

    let mut trace = Trace::default();
    trace.stop = exchange(&mut mcu, commands, &mut trace, &mut sample).err();
    trace.strict_errors = mcu.sys.strict_errors();
    trace.interruptions = mcu.sys.p.f4.f0.usart_interruptions[0].get();
    trace.gaps = crate::gaps::summarize(&mcu.sys.strict.errors.borrow());
    for (address, _) in crate::gaps::TIMER_WORDS {
        let (reads, writes) = mcu
            .sys
            .p
            .f4
            .f0
            .timer_bus
            .counts(address)
            .ok_or("unknown timer experiment")?;
        trace.timer_reads += reads;
        trace.timer_writes += writes;
    }
    Ok(trace)
}

enum Sample {
    Immediate,
    Sweep { next_ms: u32 },
    Gpio(crate::ca4_bus::Peer),
    I2c(Rc<RefCell<Climate>>),
}

impl Sample {
    fn ready(&self) -> bool {
        match self {
            Self::Immediate | Self::Sweep { .. } => true,
            Self::Gpio(peer) => peer.complete(),
            Self::I2c(peer) => peer.borrow().complete,
        }
    }
}

impl Fixture {
    // All ZA5 boots attach the sensor, including those without EEPROM.
    // The fingerprint must cover the frame even before a scripted GET.
    pub(crate) fn sensor_frame(self, selector: u32) -> Option<[u8; 6]> {
        match (selector, self) {
            (1 | 4 | 9, Self::AfterClimateSample(frame)) => Some(frame),
            (4 | 9, _) => Some(crate::scenarios::ZA5_FRAME),
            _ => None,
        }
    }
}

fn connect(mcu: &Mcu, selector: u32, fixture: Fixture) -> Result<Sample, &'static str> {
    let sys = &mcu.sys;
    match selector {
        1 => {
            // The humidifier reads GPIOC before enabling its clock. Model a
            // handoff with IOPCEN already set. The loader itself is absent.
            const AHBENR: u32 = 0x4002_1014;
            let clocks = sys.p.read(sys, AHBENR, 4);
            sys.p.write(sys, AHBENR, 4, clocks | (1 << 19));
            if let Some(frame) = fixture.sensor_frame(selector) {
                return Ok(Sample::Gpio(crate::ca4_bus::Peer::new(sys, frame)));
            }
        }
        2..=4 | 8 | 9 => {
            let bus = &mut sys.p.f4.i2c_devs.borrow_mut()[2];
            if fixture != Fixture::NoEeprom {
                bus.push((0x50, Rc::new(RefCell::new(Eeprom::erased()))));
            }
            if let Some(frame) = fixture.sensor_frame(selector) {
                let peer = Rc::new(RefCell::new(Climate {
                    frame,
                    ..Climate::default()
                }));
                bus.push((0x44, peer.clone()));
                if matches!(fixture, Fixture::AfterClimateSample(_)) {
                    return Ok(Sample::I2c(peer));
                }
            }
        }
        _ => return Err("unknown reference fixture"),
    }
    Ok(if fixture == Fixture::Sustained {
        Sample::Sweep {
            next_ms: scenarios::FIRST_EDGE_MS,
        }
    } else {
        Sample::Immediate
    })
}

// A slice can contain the final stop bit of a reply and a later
// diagnostic. Attribute each line at its terminator. On a falling RCC
// edge the USART retires the byte due on that edge before it pauses.
fn uncertain_at(cycle: u64, strict: Option<u64>, paused: Option<u64>) -> bool {
    strict.is_some_and(|at| at <= cycle) || paused.is_some_and(|at| at < cycle)
}

fn exchange(
    mcu: &mut Mcu,
    commands: &[&str],
    trace: &mut Trace,
    sample: &mut Sample,
) -> Result<(), &'static str> {
    // Startup can occupy 2.5 seconds before the first poll. Allow a
    // further one-second radio timeout per requested exchange.
    let deadline = (3000 + 1000 * commands.len() as u64) * NS_PER_MS;
    let sys = mcu.sys.clone();
    let mut pending: Option<(u64, Response)> = None;
    let mut line = Vec::new();
    let mut first_strict = (sys.strict_errors() != 0).then_some(mcu.now());
    while mcu.ns() < deadline {
        if let Sample::Sweep { next_ms } = sample {
            if mcu.ns() >= u64::from(*next_ms) * NS_PER_MS {
                let hub = &sys.p.f4;
                if hub.ports.borrow()[0].mode(3) != 2
                    || hub.ports.borrow()[0].afr[0] >> 12 & 15 != 0
                {
                    return Err("TIM15 input route unavailable");
                }
                hub.drive_pin(&sys, 0, 3, scenarios::feedback(*next_ms));
                if let Some(high) = scenarios::stop_level(*next_ms) {
                    if hub.ports.borrow()[0].mode(4) != 0 {
                        return Err("panel input unavailable");
                    }
                    hub.drive_pin(&sys, 0, 4, Some(high));
                }
                *next_ms += scenarios::EDGE_MS;
            }
        }
        // Observe the UART every 100 us at the 48 MHz operating clock.
        match mcu.run_until(mcu.now() + 4800, &mut |sys, _| {
            if let Sample::Gpio(peer) = sample {
                peer.service(sys);
            }
            Ok(None)
        }) {
            Stop::Reached => (),
            Stop::Strict(_) => {
                first_strict.get_or_insert(mcu.now());
            }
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
            let paused = sys.p.f4.f0.first_usart_interruption[0].get();
            let uncertain = uncertain_at(byte.cycle, first_strict, paused);
            trace.stop_on_line = Some(uncertain);
            let incoming = String::from_utf8(std::mem::take(&mut line))
                .map_err(|_| "invalid reference line")?;
            if pending.is_some() {
                return Err("overlapping radio exchanges");
            }
            // Answer early polls with an empty downlink. The script starts
            // only after the peer delivered a full frame on the actual bus.
            let available = if sample.ready() { commands } else { &[] };
            let response = trace.receive(incoming, available, uncertain)?;
            trace.stop_on_line = None;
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
    frame: [u8; 6],
    complete: bool,
    command: Vec<u8>,
    index: usize,
}

impl I2cDevice for Climate {
    fn start(&mut self, _: &System, read: bool) -> bool {
        // Each read consumes the preceding conversion, even if the
        // controller aborts before the last byte. A repeated START
        // discards any incomplete transfer.
        self.index = 0;
        let ready = self.command == [0x24, 0];
        self.command.clear();
        !read || ready
    }

    fn write(&mut self, _: &System, byte: u8) -> bool {
        self.command.push(byte);
        true
    }

    fn read(&mut self, _: &System) -> u8 {
        let byte = self.frame.get(self.index).copied().unwrap_or(0xff);
        self.index += 1;
        byte
    }

    fn stop(&mut self, _: &System) {
        self.complete |= self.index == self.frame.len();
        self.index = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_diagnostics_in_the_same_uart_slice_do_not_relabel_a_reply() {
        assert!(!super::uncertain_at(2880, Some(2887), None));
        assert!(!super::uncertain_at(2880, None, Some(2887)));
        assert!(!super::uncertain_at(2880, None, Some(2880)));
        assert!(super::uncertain_at(2880, Some(2880), None));
        assert!(super::uncertain_at(2888, None, Some(2887)));
        assert!(super::uncertain_at(2888, Some(2887), None));
    }

    #[test]
    fn climate_conversion_cannot_be_reused_after_an_interrupted_transfer() {
        let mcu = Mcu::new(&STM32F030C8);
        let sys = &mcu.sys;
        for (count, repeated_start) in [(1, false), (6, true)] {
            let mut peer = Climate::default();
            assert!(peer.start(sys, false));
            assert!(peer.write(sys, 0x24));
            assert!(peer.write(sys, 0));
            peer.stop(sys);
            assert!(peer.start(sys, true));
            for _ in 0..count {
                peer.read(sys);
            }
            if repeated_start {
                assert!(peer.start(sys, false));
            }
            peer.stop(sys);
            assert!(!peer.complete);
            assert!(!peer.start(sys, true));
        }
    }

    #[test]
    fn climate_readiness_requires_a_full_conversion_and_stop() {
        let mcu = Mcu::new(&STM32F030C8);
        let sys = &mcu.sys;
        let frame = crate::scenarios::ZA5_FRAME;
        let mut peer = Climate {
            frame,
            ..Climate::default()
        };
        assert!(!peer.start(sys, true));
        for count in [1, 5, 7, 6] {
            assert!(peer.start(sys, false));
            assert!(peer.write(sys, 0x24));
            assert!(peer.write(sys, 0));
            peer.stop(sys);
            assert!(peer.start(sys, true));
            for i in 0..count {
                assert_eq!(peer.read(sys), frame.get(i).copied().unwrap_or(0xff));
            }
            assert!(!peer.complete);
            peer.stop(sys);
            assert_eq!(peer.complete, count == 6);
        }
    }
}
