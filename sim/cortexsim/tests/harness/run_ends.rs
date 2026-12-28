//! The ways in which a scenario ends the run of any board: a fault, a panic, a hang, or a task
//! that comes too late. `restart.rs` tries all of them.

use super::unit::{both, MiioLink, Unit};
use super::SPARE_RAM;
use cortexsim_core::cpu::Memory;
use cortexsim_core::peripherals::nvic::irq::HARD_FAULT;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Synchronous HardFault exception entry.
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
    /// Whether the fan stood meanwhile.
    pub fn end(&mut self, how: End) -> bool {
        let mut stopped = false;
        match how {
            End::Fault => {
                both!(self, b => b.mcu.cpu.raise_sync(&b.mcu.sys, &mut b.mcu.mem, HARD_FAULT));
            }
            End::Panic => {
                // `None.expect("test")`, with the words it wants in unused RAM.
                let at = SPARE_RAM;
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
                let level = 16 + self.expected().motor_irq;
                let at = self.endless_loop();
                let back = self.go_to_from(level, at);
                assert_eq!(
                    both!(self, b => b.mcu.cpu.ipsr & 0x1ff),
                    level,
                    "motor task did not run"
                );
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
                // Take the exception normally so its architectural state is real.
                // Then model a failed stack save without making the emulator write
                // an unmapped exception frame before executing the handler.
                both!(self, b => {
                    b.mcu.cpu.raise_sync(&b.mcu.sys, &mut b.mcu.mem, HARD_FAULT);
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
