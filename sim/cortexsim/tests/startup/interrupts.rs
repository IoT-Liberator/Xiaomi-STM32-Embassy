//! Synthetic handoff on the transfer images. The loader must prevent
//! exception entry before the application can execute its first instruction.
use crate::harness::unit::{MiioLink, Unit};

const AIRCR: u32 = 0xe000_ed0c;
const ISER: u32 = 0xe000_e100;
const ISPR: u32 = 0xe000_e200;
// RCC is unused by the application, so any service of it is a fault.
const UNUSED: u32 = 1 << 5;

/// Only offset zero starts masked by the loader. At every later offset
/// the reset stub must already have masked interrupts itself. A request
/// arriving after cleanup must stay disabled as well.
pub fn drops_loader_interrupts_before_unmasking() {
    for offset in 0..=8 {
        let mut u = Unit::fresh();
        let mcu = &mut u.transfer().mcu;
        mcu.cpu.regs.primask = u32::from(offset == 0);
        let sys = mcu.sys.clone();
        let read = |reg| sys.p.probe_read(&sys, reg, 4) & UNUSED;
        sys.p.probe_write(&sys, ISER, 4, UNUSED);
        for _ in 0..offset {
            mcu.step();
        }
        assert_eq!(mcu.cpu.regs.primask, 1, "unmasked at entry + {offset}");
        assert_ne!(read(ISER), 0);
        sys.p.probe_write(&sys, ISPR, 4, UNUSED);
        assert_ne!(read(ISPR), 0);
        u.run(1);
        assert_eq!(read(ISER), 0, "still enabled after entry + {offset}");
        assert_eq!(read(ISPR), 0, "not cleared after entry + {offset}");
        sys.p.probe_write(&sys, ISPR, 4, UNUSED);
        u.run(50);
        assert_eq!(read(ISPR), UNUSED, "late request was consumed");
        assert_eq!(u.failed_starts(), Some(1));
        assert_eq!(u.resets(), 0);
    }
}

/// CortexSim models the priority-group register, not subpriority arbitration.
/// Prove independent ownership of the mask by running the fan supervisor.
pub fn restores_preemption_after_an_inherited_priority_mask() {
    let mut u = Unit::fresh();
    let mcu = &mut u.transfer().mcu;
    let sys = mcu.sys.clone();
    let group = || sys.p.probe_read(&sys, AIRCR, 4) & 0x700;
    sys.p.probe_write(&sys, AIRCR, 4, 0x05fa_0700);
    mcu.cpu.regs.basepri = 0x10;
    assert_eq!(group(), 0x700);
    u.run(6000);
    assert_eq!(group(), 0, "inherited IRQ priority grouping");
    assert_eq!(u.failed_starts(), Some(0));
    u.on();
    assert!(u.clock() > 0, "no motor after inherited BASEPRI");
    assert_eq!(u.resets(), 0);
}
