//! Exercise the gas path through the simulated sensor bus. The supplied
//! CortexSim SGP30 returns its warm-up pair forever. Keep its transaction
//! timing, address matching, command checks and CRC handling and vary only
//! the two measurement payloads. An optional part here is a wiring hypothesis.
use super::unit::Unit;
use cortexsim_core::{
    f4::{F4Hub, I2cDevice},
    system::System,
};
use firmware_scenarios::devices::{sht4x::words, Sgp30};
use std::{cell::RefCell, rc::Rc};

pub struct Gas {
    pub device: Sgp30,
    command: Vec<u8>,
    data: std::vec::IntoIter<u8>,
    ready_ms: u64,
    pub feature_reads: usize,
    pub iaq_ms: Vec<u64>,
    pub ppb: u16,
    pub corrupt: bool,
}

impl Gas {
    /// The standard simulation cycles raw ethanol once every 12 samples.
    /// Hold it steady when only a particle measurement should change Auto.
    pub fn steady_if_fitted(unit: &mut Unit) {
        if let Some(device) = &unit.board.b.gas {
            let features = device.borrow().features;
            Self::attach(unit, features);
        }
    }

    pub fn attach(unit: &mut Unit, features: u16) -> Rc<RefCell<Self>> {
        let (bus, address) = unit
            .board
            .b
            .product
            .gas_route()
            .expect("one gas location")
            .expect("a fitted sensor or optional wiring footprint");
        let mut device = Sgp30::new();
        device.features = features;
        let gas = Rc::new(RefCell::new(Self {
            device,
            command: Vec::new(),
            data: Vec::new().into_iter(),
            ready_ms: u64::MAX,
            feature_reads: 0,
            iaq_ms: Vec::new(),
            ppb: 0,
            corrupt: false,
        }));
        let system = &unit.transfer().mcu.sys;
        let mut buses = system.p.f4.i2c_devs.borrow_mut();
        let devices = &mut buses[bus];
        devices.retain(|(existing, _)| *existing != address);
        devices.push((address, gas.clone()));
        gas
    }
}

impl I2cDevice for Gas {
    fn start(&mut self, system: &System, read: bool) -> bool {
        if !self.device.start(system, read) {
            return false;
        }
        if !read {
            self.command.clear();
        }
        true
    }

    fn write(&mut self, system: &System, byte: u8) -> bool {
        self.command.push(byte);
        self.device.write(system, byte)
    }

    fn read(&mut self, system: &System) -> u8 {
        let value = self.device.read(system);
        self.data.next().unwrap_or(value)
    }

    fn stop(&mut self, system: &System) {
        self.device.stop(system);
        let now = system.p.f4.ps(F4Hub::now(system)) / 1_000_000_000;
        self.data = match self.command.as_slice() {
            [0x20, 0x2f] => {
                self.feature_reads += 1;
                vec![]
            }
            [0x20, 0x03] => {
                self.ready_ms = now + 15_000;
                vec![]
            }
            [0x20, 0x08] => {
                self.iaq_ms.push(now);
                let mut frame = words(&[400, if now < self.ready_ms { 0 } else { self.ppb }]);
                if self.corrupt {
                    frame[5] ^= 1;
                }
                frame
            }
            [0x20, 0x50] => words(&[self.device.hydrogen, self.device.ethanol]),
            _ => vec![],
        }
        .into_iter();
        self.command.clear();
    }
}
