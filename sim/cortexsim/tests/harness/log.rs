//! Collect RTT from a firmware image with a defmt log.
use cortexsim_core::cpu::Memory;
use cortexsim_purifier::{defmt::Table, elf::Elf};

/// The log as a debug probe reads it, from a ring buffer in RAM.
pub struct Log {
    table: Table,
    at: u32,
    read: u32,
    bytes: Vec<u8>,
}

impl Log {
    pub fn from_elf(symbols: &[u8], elf: &Elf) -> Self {
        Self {
            table: Table::from_elf(symbols).expect("log messages"),
            at: elf.symbol("_SEGGER_RTT").expect("the image has no log"),
            read: 0,
            bytes: vec![],
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.table.decode_stream(&self.bytes)
    }

    /// Take what is new. The application must have started its log.
    pub fn poll(&mut self, mem: &impl Memory) {
        // The control block: a mark of 16 bytes, two counts, then the first
        // channel with its name, buffer, size, write and read positions.
        if mem.read32(self.at) != u32::from_le_bytes(*b"SEGG") {
            self.read = 0;
            return;
        }
        let word = |i: u32| mem.read32(self.at + 24 + 4 * i);
        let (buffer, size, write) = (word(1), word(2), word(3));
        while self.read != write && write < size {
            self.bytes.push(mem.read8(buffer + self.read));
            self.read = (self.read + 1) % size;
        }
    }
}
