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
                // The 3H's supervisor runs in the interrupt of SPI4.
                let level = if self.id == "mb3" { 16 + 84 } else { 0 };
                let at = self.endless_loop();
                let back = self.go_to_from(level, at);
                let resets = self.resets();
                for _ in 0..40 {
                    self.run(10);
                    stopped |= self.clock() == 0;
                }
                if self.resets() == resets {
                    both!(self, b => b.mcu.cpu.regs.r[15] = back);
                }
            }
            End::MaskedHang => {
                self.hang();
                both!(self, b => b.mcu.cpu.regs.primask = 1);
            }
        }
        stopped
    }
}
