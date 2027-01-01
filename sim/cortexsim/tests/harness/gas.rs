//! Exercise the gas path on the real simulated bus. Keep independent
//! observations of feature discovery and IAQ cadence around the SGP30.
use super::unit::Unit;
use cortexsim_core::{f4::I2cDevice, system::System};
use cortexsim_devices::{Io, RawSignals, Sgp30};
use std::{cell::RefCell, rc::Rc};

pub struct Gas {
    pub device: Sgp30,
    command: Vec<u8>,
    read_index: usize,
    corrupt_iaq: bool,
    pub feature_reads: usize,
    pub iaq_ms: Vec<u64>,
    pub ppb: u16,
    pub corrupt: bool,
}

impl Gas {
    /// Hold raw signals steady when only a particle measurement should change Auto.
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
        device.raw = vec![RawSignals {
            hydrogen: 12_345,
            ethanol: 19_500,
        }];
        let gas = Rc::new(RefCell::new(Self {
            device,
            command: Vec::new(),
            read_index: 0,
            corrupt_iaq: false,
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

    fn observe_command(&mut self, system: &System) {
        if self.command.is_empty() {
            return;
        }
        let iaq = self.command == [0x20, 0x08];
        if iaq {
            self.iaq_ms.push(Io::new(system).now_ps() / 1_000_000_000);
        } else if self.command == [0x20, 0x2F] {
            self.feature_reads += 1;
        }
        self.corrupt_iaq = iaq && self.corrupt;
        self.device.corrupt_crc = self.corrupt_iaq;
        self.device.tvoc_ppb = self.ppb;
        self.read_index = 0;
        self.command.clear();
    }
}

impl I2cDevice for Gas {
    fn start(&mut self, system: &System, read: bool) -> bool {
        self.observe_command(system);
        self.device.start(system, read)
    }

    fn write(&mut self, system: &System, byte: u8) -> bool {
        let accepted = self.device.write(system, byte);
        if accepted {
            self.command.push(byte);
        }
        accepted
    }

    fn read(&mut self, system: &System) -> u8 {
        let value = self.device.read(system);
        let index = self.read_index;
        self.read_index += 1;
        // The shared model inverts every CRC in the selected response.
        // Preserve the original fault: only bit zero of the TVOC CRC.
        match (self.corrupt_iaq, index) {
            (true, 2) => value ^ 0xFF,
            (true, 5) => value ^ 0xFE,
            _ => value,
        }
    }

    fn stop(&mut self, system: &System) {
        self.observe_command(system);
        self.device.stop(system);
    }
}
