//! Synthetic slot handoff. Apply the register state seen on the 3H
//! and execute a minimal jump stub, without loading a manufacturer image.
//! See docs/firmware/bootloaders.md, section 4.3.
use super::sim::SlotSim;

impl SlotSim {
    /// Interrupt lines 15, 57, 58 and 70 enabled plus the unused line 5, SysTick counting
    /// with its interrupt off, both USARTs enabled.
    pub fn preset_stock_handoff(&mut self) {
        self.write32(0xE000_E100, 0x0000_8020);
        self.write32(0xE000_E104, 0x0600_0000);
        self.write32(0xE000_E108, 0x0000_0040);
        self.write32(0xE000_E014, 0x3E7F);
        self.write32(0xE000_E010, 0x5);
        self.write32(0x4001_100C, 0x200C);
        self.write32(0x4000_440C, 0x200C);
    }

    /// The end of a loader: four no-ops at 0x08000100, then load the slot's reset entry
    /// and call it, on the loader's stack. The core starts there.
    pub fn install_loader_epilogue(&mut self) {
        let vector = self.read32(0x0800_C204);
        for a in [0x0800_0100u32, 0x0800_0102, 0x0800_0104, 0x0800_0106] {
            self.b.mcu.load(&0xBF00u16.to_le_bytes(), a);
        }
        // ldr r0, [pc, #4]; blx r0; b .; literal: the reset entry.
        for (a, h) in [
            (0x0800_0108u32, 0x4801u16),
            (0x0800_010A, 0x4780),
            (0x0800_010C, 0xE7FE),
        ] {
            self.b.mcu.load(&h.to_le_bytes(), a);
        }
        self.b.mcu.load(&vector.to_le_bytes(), 0x0800_0110);
        let regs = &mut self.b.mcu.cpu.regs;
        regs.r[13] = 0x2000_1000;
        regs.msp = 0x2000_1000;
        regs.r[15] = 0x0800_0100 | 1;
        self.b.mcu.cpu.sleeping = false;
    }
}
