//! The ways in which a scenario ends the run of any board: a fault, a panic, a hang, or a task
//! that comes too late. `restart.rs` tries all of them.

use super::any_board::{MiioLink, Unit, both};
use super::spare_ram;
use cortexsim_core::cpu::Memory;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// The first instruction of the HardFault handler.
    Fault,
    /// The panic handler.
    Panic,
    /// The main loop stops, interrupts go on.
    Hang,
    /// It stops with all interrupts masked: only the watchdog is left.
    MaskedHang,
    /// What drives the motor is 400 ms late, once, and goes on.
    Late,
    /// The failing instruction used up the entire stack.
    NoStackLeft,
}

impl Unit {
    fn symbol(&mut self, name: &str) -> u32 {
        both!(self, b => b.elf.symbols.iter().find(|s| s.2 == name || s.2.ends_with(name)).unwrap_or_else(|| panic!("no {name}")).0)
    }
    /// Whether the fan stood meanwhile.
    pub fn end(&mut self, how: End) -> bool {
        let mut stopped = false;
        match how {
            End::Fault => {
                let at = self.symbol("HardFault");
                self.go_to(at);
            }
            End::Panic => {
                // `None.expect("test")`, with the words it wants in unused RAM.
                let at = spare_ram(self.id);
                let panic = both!(self, b => {
                    for (i, w) in [u32::from_le_bytes(*b"test"), 0, at, 4, 1, 1].into_iter().enumerate() {
                        b.mcu.mem.write32(at + 4 * i as u32, w);
                    }
                    let find = |t: &str| b.elf.symbols.iter().find(|s| s.2.contains(t)).map(|s| s.0);
                    find("option13expect_failed").or_else(|| find("option::expect_failed")).or_else(|| find("rust_begin_unwind")).expect("the panic")
                });
                self.go_to(panic);
                both!(self, b => (b.mcu.cpu.regs.r[0], b.mcu.cpu.regs.r[1], b.mcu.cpu.regs.r[2]) = (at, 4, at + 8));
            }
            End::Hang => self.hang(),
            End::Late => {
                // SPI4 on STM32F412, SPI3 on GD32F303.
                let level = 16 + if matches!(self.id, "mb3" | "meb1") { 84 } else { 51 };
                let at = self.endless_loop();
                let back = self.go_to_from(level, at);
                assert_eq!(both!(self, b => b.mcu.cpu.ipsr & 0x1ff), level, "motor task did not run");
                let resets = self.resets();
                for _ in 0..40 {
                    self.run(10);
                    stopped |= self.clock() == 0;
                }
                if self.resets() == resets {
                    both!(self, b => b.mcu.cpu.regs.r[15] = back);
                }
            }
            End::NoStackLeft => {
                // As the core comes to the handler: at its level, with the frame below RAM.
                // From there the program must not use this stack, or the run fails.
                let at = self.symbol("HardFault");
                self.go_to(at);
                both!(self, b => {
                    b.mcu.sys.p.nvic.borrow_mut().push_active(-13);
                    b.mcu.sys.vect_active.set(3);
                    b.mcu.cpu.ipsr = 3;
                    b.mcu.cpu.regs.r[13] = 0x1FFF_FFE0;
                    b.mcu.cpu.regs.msp = 0x1FFF_FFE0;
                });
            }
            End::MaskedHang => {
                self.hang();
                both!(self, b => b.mcu.cpu.regs.primask = 1);
            }
        }
        stopped
    }
}
