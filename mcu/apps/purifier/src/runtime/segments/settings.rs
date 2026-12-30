//! Single-owner EEPROM access on the board's dedicated I²C peripheral.
//! `Records::step` in `mcu/crates/purifier-storage/src/segmented.rs` owns the
//! startup reads, the sparse layout and write confirmation. Its `can_restore`
//! callback checks live setting ownership and `restore` updates the report baseline.
//! The OLED adapter applies the same precedence in `../../storage/settings.rs`.
//! One visit handles at most one data byte. Programming never spins or
//! sleeps in the control loop. A bus fault leaves the settings volatile.
use super::registers::{RCC, alternate_function, open_drain, read, update, write};
use core::task::Poll;
use miot_session::{Properties, Reports, Value};
use purifier::{Appliance, Numeric};
use purifier_boards::{BoardProfile, I2cBus};
use purifier_storage::segmented::{Port, Preference, Records, SettingOwner};

pub struct Memory {
    records: Records,
    bus: Bus,
    last_sample: u32,
}

impl Memory {
    pub fn new(board: &BoardProfile) -> Self {
        Self {
            records: Records::new(board.protocol.properties),
            bus: Bus::new(board.eeprom),
            last_sample: u32::MAX,
        }
    }

    /// Merge verified settings into the live unit and its report baseline.
    pub fn step(
        &mut self,
        now: u64,
        unit: &mut Appliance<Numeric>,
        reports: &mut Reports<Appliance<Numeric>>,
    ) {
        // Only the low ticks are needed for equality and short elapsed
        // intervals. Wrapping subtraction also covers tick rollover.
        let now = now as u32;
        // Sample one setting per millisecond. Pending bus traffic proceeds
        // on every pass, including the read-back of a changed setting.
        if self.records.tracking() {
            if now == self.last_sample {
                return;
            }
            self.last_sample = now;
        }
        self.records.step(&mut Owner {
            now,
            unit,
            reports,
            bus: &mut self.bus,
        });
        unit.set_storage_fault(self.records.faulted());
    }
}

struct Owner<'a> {
    now: u32,
    unit: &'a mut Appliance<Numeric>,
    reports: &'a mut Reports<Appliance<Numeric>>,
    bus: &'a mut Bus,
}

impl Port for Owner<'_> {
    fn read(&mut self, address: u16, bytes: &mut [u8]) -> Poll<bool> {
        self.bus.transfer(self.now, address, &[], bytes)
    }

    fn program(&mut self, address: u16, bytes: &[u8]) -> Poll<bool> {
        self.bus.transfer(self.now, address, bytes, &mut [])
    }

    fn restore_filter(&mut self, seconds: u32) {
        self.unit.restore_filter(seconds);
    }

    fn filter_checkpoint(&self, saved: u32) -> Option<u32> {
        self.unit.filter_checkpoint(saved)
    }

    fn can_restore(&self, preference: &Preference) -> bool {
        match preference.owner {
            SettingOwner::Controller(setting) => self.unit.can_restore_setting(setting),
            SettingOwner::TemperatureUnit => self.unit.can_restore_unit(),
        }
    }

    // Records validates the complete group before this in-place replay.
    // Every verified field must be accepted by the same numeric writer on
    // the live state and report snapshots. See the exhaustive preference
    // test in apps/purifier/tests/segmented.
    fn restore(&mut self, (s, p): (u16, u16), value: u16) -> bool {
        let value = if matches!((s, p), (6 | 8, 1)) {
            Value::Bool(value != 0)
        } else {
            Value::Int(i32::from(value))
        };
        if self.unit.write_numeric(s, p, value).is_err() {
            return false;
        }
        self.reports.restore_baseline(|snapshot| {
            let _ = snapshot.write_numeric(s, p, value);
        });
        true
    }

    fn requested(&self, (s, p): (u16, u16)) -> Option<u16> {
        match self.unit.read_numeric(s, p).ok()? {
            Value::Bool(v) => Some(u16::from(v)),
            Value::Int(v) => u16::try_from(v).ok(),
            _ => None,
        }
    }
}

const START: u32 = 1 << 13;
const READ: u32 = 1 << 10;
const AUTO_END: u32 = 1 << 25;
const TX_READY: u32 = 1 << 1;
const RX_READY: u32 = 1 << 2;
const STOP: u32 = 1 << 5;
const COMPLETE: u32 = 1 << 6;
// Acknowledge failure, bus error, lost arbitration and overrun.
const ERRORS: u32 = (1 << 4) | (1 << 8) | (1 << 9) | (1 << 10);

enum Phase {
    Idle,
    Programming,
    Send(usize),
    Receive(usize),
    Stop,
}

struct Bus {
    base: u32,
    address: u32,
    phase: Phase,
    started: u32,
}

impl Bus {
    fn new(route: I2cBus) -> Self {
        let (base, gate, af) = match route.peripheral {
            Some((1, af)) => {
                // RCC_CFGR3.I2C1SW selects SYSCLK instead of the 8 MHz HSI.
                // I2C2 already uses the 48 MHz peripheral clock.
                update(RCC + 0x30, 0, 1 << 4);
                (0x4000_5400, 21, af)
            }
            Some((2, af)) => (0x4000_5800, 22, af),
            _ => unreachable!(),
        };
        for pin in [route.scl, route.sda] {
            open_drain(pin);
            alternate_function(pin, af);
        }
        update(RCC + 0x1c, 0, 1 << gate);
        // Same nominal 100 kHz timing as the climate bus.
        write(base + 0x10, 0x30a5_3a3b);
        write(base, 1);
        Self {
            base,
            address: u32::from(route.addresses[0]) << 1,
            phase: Phase::Idle,
            started: 0,
        }
    }

    fn transfer(&mut self, now: u32, offset: u16, data: &[u8], out: &mut [u8]) -> Poll<bool> {
        let base = self.base;
        let send_len = 2 + data.len();
        let elapsed = now.wrapping_sub(self.started);
        if matches!(self.phase, Phase::Idle | Phase::Programming) {
            // Following a page write allow five full milliseconds after
            // STOP, plus the remainder of the current tick.
            if matches!(self.phase, Phase::Idle) || elapsed >= 6 {
                // A random read needs a repeated START after the address.
                let end = if out.is_empty() { AUTO_END } else { 0 };
                write(
                    base + 4,
                    self.address | START | end | (send_len as u32) << 16,
                );
                self.phase = Phase::Send(0);
                self.started = now;
            }
            return Poll::Pending;
        }
        let status = read(base + 0x18);
        if status & ERRORS != 0 || elapsed >= 10 {
            write(base, 0);
            return Poll::Ready(false);
        }
        match self.phase {
            Phase::Send(i) if i < send_len && status & TX_READY != 0 => {
                let byte = if i < 2 {
                    offset.to_be_bytes()[i]
                } else {
                    data[i - 2]
                };
                write(base + 0x28, u32::from(byte));
                self.phase = if i + 1 == send_len && out.is_empty() {
                    Phase::Stop
                } else {
                    Phase::Send(i + 1)
                };
            }
            Phase::Send(2) if !out.is_empty() && status & COMPLETE != 0 => {
                write(
                    base + 4,
                    self.address | START | READ | AUTO_END | (out.len() as u32) << 16,
                );
                self.phase = Phase::Receive(0);
            }
            Phase::Receive(i) if status & RX_READY != 0 => {
                out[i] = read(base + 0x24) as u8;
                self.phase = if i + 1 == out.len() {
                    Phase::Stop
                } else {
                    Phase::Receive(i + 1)
                };
            }
            Phase::Stop if status & STOP != 0 => {
                write(base + 0x1c, STOP);
                self.phase = if out.is_empty() {
                    Phase::Programming
                } else {
                    Phase::Idle
                };
                self.started = now;
                return Poll::Ready(true);
            }
            _ => {}
        }
        Poll::Pending
    }
}
