//! Test peer for the particle port. It replaces the simulated PMS peripheral,
//! so every issued byte has one author and a 9600 8N1 character time.
//! Scripts decide separately whether the module hears TX, answers, and
//! resumes measurements after Wake or a qualified pin pulse.
use cortexsim_core::f4::PinEvent;
use cortexsim_purifier::devices::{Device, Io, Pms, UartFeed};
use std::{cell::RefCell, rc::Rc};

type Shared<T> = Rc<RefCell<T>>;

pub const VERSION: &[u8] = &[0x11, 1, 0x1e, 0xd0];
pub const SERIAL: &[u8] = &[0x11, 1, 0x1f, 0xcf];
pub const CALIBRATION: &[u8] = &[0x11, 1, 7, 0xe7];
pub const WAKE: &[u8] = &[0x43, 0x4d, 0xe4, 0, 1, 1, 0x75];
pub const SERIAL_DATA: &[u8] = &[0, 0, 0, 1, 0, 2, 0, 3, 0, 4];
pub const DIALOGUE: [&[u8]; 4] = [VERSION, SERIAL, CALIBRATION, WAKE];

pub fn reply(cmd: u8, data: &[u8]) -> Vec<u8> {
    let mut bytes = vec![0x16, data.len() as u8 + 1, cmd];
    bytes.extend(data);
    bytes.push(bytes.iter().fold(0u8, |a, b| a.wrapping_sub(*b)));
    bytes
}

/// Deliberately independent of the production encoder.
pub fn measurement(header: u8, version: u8, pm: u16) -> [u8; 32] {
    let mut frame = [0; 32];
    frame[..4].copy_from_slice(&[header, 0x4d, 0, 28]);
    frame[6..8].copy_from_slice(&pm.to_be_bytes());
    frame[12..14].copy_from_slice(&pm.to_be_bytes());
    frame[28] = version;
    checksum(&mut frame);
    frame
}

pub fn checksum(frame: &mut [u8; 32]) {
    let sum = frame[..30].iter().map(|&v| u16::from(v)).sum::<u16>();
    frame[30..].copy_from_slice(&sum.to_be_bytes());
}

#[derive(Clone)]
pub struct Peer(Shared<Port>);

impl Peer {
    pub fn replace(
        devices: &mut Vec<Shared<dyn Device>>,
        pms: &Shared<Pms>,
        unassigned: &'static [(u8, u8)],
    ) -> Self {
        let old: Shared<dyn Device> = pms.clone();
        let slot = devices
            .iter_mut()
            .find(|d| Rc::ptr_eq(d, &old))
            .expect("PMS device");
        let s = pms.borrow();
        let port = Rc::new(RefCell::new(Port {
            serial: UartFeed::new(s.uart, s.uart_base, 9600),
            pin: s.set_pin,
            unassigned,
            edges: Vec::new(),
            writes: Vec::new(),
        }));
        *slot = port.clone();
        Self(port)
    }
    pub fn send(&self, now: u64, bytes: &[u8]) {
        self.0.borrow_mut().serial.send(now, bytes);
    }
    pub fn sent(&self) -> Vec<u8> {
        self.0.borrow().writes.iter().map(|x| x.1).collect()
    }
    pub fn last_tx_ps(&self) -> u64 {
        self.0.borrow().writes.last().unwrap().0
    }
    pub fn transitions_ps(&self) -> Vec<(u64, bool)> {
        self.0.borrow().edges.clone()
    }
    pub fn clear(&self) {
        let mut p = self.0.borrow_mut();
        p.writes.clear();
        p.edges.clear();
    }
}

struct Port {
    serial: UartFeed,
    pin: (u8, u8),
    unassigned: &'static [(u8, u8)],
    edges: Vec<(u64, bool)>,
    writes: Vec<(u64, u8)>,
}
impl Device for Port {
    fn pin(&mut self, io: &Io, e: &PinEvent) {
        assert!(
            !self.unassigned.contains(&(e.port, e.pin)),
            "unassigned line changed"
        );
        if (e.port, e.pin) == self.pin {
            self.edges.push((io.ps(e.cycle), e.level));
        }
    }
    fn uart(&mut self, io: &Io, index: usize, byte: u8, cycle: u64) {
        if index == self.serial.uart {
            self.writes.push((io.ps(cycle), byte));
        }
    }
    fn next_ps(&self) -> Option<u64> {
        self.serial.next_ps()
    }
    fn act(&mut self, io: &Io, now: u64) {
        self.serial.act(io, now)
    }
}

/// Compare workloads in the same machine model. Executed and skipped
/// cycles describe the simulator, not CPU utilization on a physical board.
/// A polling loop can execute during an entire idle interval.
pub fn report_cycles(
    id: &str,
    activity: &str,
    start: cortexsim_core::mcu::Stats,
    end: cortexsim_core::mcu::Stats,
) {
    let executed = end.executed - start.executed;
    let slept = end.slept - start.slept;
    eprintln!("Particle UART simulator cycles: {id} {activity} executed={executed} slept={slept}");
}

/// Approximate high-water mark of simulated stack writes. Absolute
/// headroom is a property of the linked image and the path exercised.
/// Untouched reserve, register-only allocation and coincidental paint
/// matches cannot be distinguished by this observation.
pub struct Stack {
    base: u32,
    end: u32,
}
impl Stack {
    const PAINT: u32 = 0xa5a5_a5a5;

    pub fn mark(m: &mut cortexsim_core::mcu::Mcu, base: u32, end: u32) -> Self {
        use cortexsim_core::cpu::Memory;
        for addr in (base..end).step_by(4) {
            m.mem.write32(addr, Self::PAINT);
        }
        Self { base, end }
    }
    pub fn report(&self, id: &str, m: &cortexsim_core::mcu::Mcu) {
        use cortexsim_core::cpu::Memory;
        let headroom = (self.base..self.end)
            .step_by(4)
            .take_while(|a| m.mem.read32(*a) == Self::PAINT)
            .count()
            * 4;
        let touched = (self.end - self.base) as usize - headroom;
        eprintln!("Particle UART simulator stack: {id} deepest_write_bytes={touched} untouched_bytes={headroom}");
    }
}
