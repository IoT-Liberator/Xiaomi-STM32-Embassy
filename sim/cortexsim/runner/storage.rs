//! Expose the board's live EEPROM to the host without simulating bus traffic.
use crate::cosim::{MemoryCounts, PersistentMemory};
use crate::devices::Ee24;
use std::cell::RefCell;
use std::rc::Rc;

pub(super) struct Eeprom(pub(super) Rc<RefCell<Ee24>>);

impl PersistentMemory for Eeprom {
    fn size(&self) -> usize {
        self.0.borrow().memory.len()
    }
    fn load(&mut self, image: &[u8]) {
        self.0.borrow_mut().load(image);
    }
    fn read(&self, at: usize, len: usize) -> Vec<u8> {
        self.0.borrow().memory[at..][..len].to_vec()
    }
    fn write(&mut self, at: usize, data: &[u8]) {
        self.0.borrow_mut().memory[at..][..data.len()].copy_from_slice(data);
    }
    fn blank(&mut self) {
        self.0.borrow_mut().blank();
    }
    fn counts(&self) -> MemoryCounts {
        let memory = self.0.borrow();
        MemoryCounts {
            reads: memory.reads,
            read_bytes: memory.read_bytes,
            data_writes: memory.data_writes,
            write_cycles: memory.write_cycles,
            busy_nacks: memory.busy_nacks,
            aborted_writes: memory.aborted_writes,
        }
    }
}
