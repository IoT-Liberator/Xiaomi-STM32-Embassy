//! Run the packed slot on CortexSim, either in isolation at its early vectors
//! or by continuing execution after the captured loader transfers control.
//! The slot vectors and the matching ELF supply the entry points.
use super::{host::Host, image::*, machine::*};
use cortexsim_core::cpu::Memory;

mod attempts;
mod faults;
mod handoff;
mod slot;
mod update;

const RUNTIME: u32 = PRIMARY + 0x400;
const AIRCR: u32 = 0xe000_ed0c;
const RESET_REQUEST: u32 = 0x05fa_0004;
const RAM_SIZE: u32 = 0x40000;

// Independent encoding of the retained record described in docs/firmware/boot-attempt.md.
fn encoded(count: u8) -> u32 {
    0xb07a_0000 | u32::from(count) << 8 | u32::from(!count)
}

fn isolated(slot: &[u8]) -> Machine {
    let mut m = Machine::new(&[0xff; 0x8000], 0, slot, &[], Host::silent());
    m.mcu.start_at_vector_table(VECTOR);
    // Starting at the slot itself reads the same vector watched at handoff.
    assert_eq!(m.mcu.sys.swd.take_trip(), Some((VECTOR + 4, 2)));
    m.mcu.resume_watch();
    m.mcu.cpu.deliver_irqs = false;
    m
}

fn from_loader(slot: &[u8]) -> Machine {
    let mut m = Machine::new(stock(), 0, slot, &[], Host::silent());
    enter(&mut m, slot);
    m
}

fn enter(m: &mut Machine, slot: &[u8]) {
    m.stop_at_app = true;
    assert_eq!(m.run(), Exit::Entry);
    assert_eq!(m.pc(), word(slot, 0x204) & !1);
    assert_eq!(m.reg(VTOR), VECTOR);
    assert!(m.changes.operations.is_empty());
    assert_ne!(m.mcu.cpu.sp(), word(slot, 0x200));
    m.stop_at_app = false;
}

fn record(m: &Machine) -> u32 {
    m.reg(RECORD_ADDR)
}

fn set_record(m: &mut Machine, value: u32) {
    m.mcu.mem.write32(RECORD_ADDR, value);
}

fn masked(m: &Machine) -> bool {
    m.mcu.cpu.regs.primask & 1 != 0
}

/// Single-step while observing the first RAM address touched by each store
/// and every MMIO write. The CortexSim peripheral write tap excludes SRAM.
struct Trace {
    watch: u32,
    writes: Vec<(u32, u32)>,
    only_word_stores: bool,
    unmasked: bool,
    outside_stack: bool,
    sp: u32,
}

impl Trace {
    fn new(m: &Machine, sp: u32) -> Self {
        m.mcu.sys.take_watched_writes();
        let watch = m.mcu.sys.swd.add_watch(1, RAM, RAM_SIZE);
        assert!(watch >= 0);
        Self {
            watch: watch as u32,
            writes: vec![],
            only_word_stores: true,
            unmasked: false,
            outside_stack: false,
            sp,
        }
    }
    fn finish(&self, m: &Machine) {
        m.mcu.sys.swd.remove_watch(self.watch);
        m.check();
    }
    fn step(&mut self, m: &mut Machine) {
        let interrupt_masked = masked(m);
        let pc = m.pc();
        let previous = self.writes.len();
        let cycles = m.mcu.step();
        assert_eq!(cycles, 1, "CPU stopped at {pc:#x}");
        if let Some((a, kind)) = m.mcu.sys.swd.take_trip() {
            m.mcu.resume_watch();
            assert_eq!(kind, 1);
            assert!(
                (RAM..RAM + RAM_SIZE).contains(&a),
                "unexpected store outside RAM"
            );
            if a != RECORD_ADDR && !(self.sp - 0x100..=self.sp - 4).contains(&a) {
                self.outside_stack = true
            }
            self.unmasked |= !interrupt_masked;
            self.writes.push((a, m.reg(a & !3)));
        }
        for (_, a, value) in m.mcu.sys.take_watched_writes() {
            self.unmasked |= !interrupt_masked;
            self.writes.push((a, value));
        }
        if self.writes.len() > previous {
            // Neither tap reports access width. The early stubs use the
            // Thumb STR (immediate) encoding for each aligned word store.
            self.only_word_stores &= m.mcu.mem.read16_raw(pc) & 0xf800 == 0x6000;
        }
    }
    fn until(&mut self, m: &mut Machine, limit: usize, done: impl Fn(&Machine, &Self) -> bool) {
        for _ in 0..limit {
            self.step(m);
            if done(m, self) {
                return;
            }
        }
        panic!("did not reach the expected startup stage after {limit} instructions");
    }
}

fn restore_stack(m: &mut Machine, slot: &[u8]) {
    let sp = word(slot, 0x200);
    let mut trace = Trace::new(m, sp);
    trace.until(m, 300, |m, _| m.mcu.cpu.sp() == sp);
    trace.finish(m);
    assert!(trace.only_word_stores);
    assert_eq!(trace.writes, [(RECORD_ADDR, record(m))]);
}
