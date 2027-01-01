//! The ways in which a scenario ends the run of any board: a fault, a panic, a hang, or a task
//! that comes too late. `restart.rs` tries all of them.

use super::unit::{MiioLink, Unit};
use super::SPARE_RAM;
use cortexsim_core::cpu::Memory;
use cortexsim_core::peripherals::nvic::irq::HARD_FAULT;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    /// Synchronous HardFault exception entry.
    Fault,
    /// The panic handler.
    Panic,
    /// The same panic, while the interrupted motor task owns the fan.
    SupervisorPanic,
    /// The window watchdog line has no handler on any transfer board.
    UnhandledIrq,
    /// The motor executor hangs while the independent deadline remains armed.
    SupervisorStall,
    /// Thread mode hangs with only the deadline interrupt unmasked.
    SectionStall,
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
    /// Leave a deliberately damaged backup record for the next stop.
    pub fn damage_attempt_record(&mut self) {
        assert_eq!(self.failed_starts(), Some(0));
        let high = super::profile::attempt_registers(self.id)[0];
        let sys = self.transfer().mcu.sys.clone();
        sys.p.probe_write(&sys, high, 4, 0);
        assert_eq!(self.failed_starts(), None);
    }

    /// Whether the fan stood meanwhile.
    pub fn end(&mut self, how: End) -> bool {
        let mut stopped = false;
        match how {
            End::Fault => {
                self.board.b.mcu.cpu.raise_sync(
                    &self.board.b.mcu.sys,
                    &mut self.board.b.mcu.mem,
                    HARD_FAULT,
                );
            }
            End::UnhandledIrq => {
                let sys = self.transfer().mcu.sys.clone();
                assert_eq!(sys.p.probe_read(&sys, 0xe000_e100, 4) & 1, 0);
                sys.p.probe_write(&sys, 0xe000_e200, 4, 1);
                sys.p.probe_write(&sys, 0xe000_e100, 4, 1);
            }
            End::Panic | End::SupervisorPanic => {
                // `None.expect("test")`, with the words it wants in unused RAM.
                let at = SPARE_RAM;
                let panic = {
                    let b = &mut self.board.b;
                    for (i, w) in [u32::from_le_bytes(*b"test"), 0, at, 4, 1, 1]
                        .into_iter()
                        .enumerate()
                    {
                        b.mcu.mem.write32(at + 4 * i as u32, w);
                    }
                    let find =
                        |t: &str| b.elf.symbols.iter().find(|s| s.2.contains(t)).map(|s| s.0);
                    find("option13expect_failed")
                        .or_else(|| find("option::expect_failed"))
                        .or_else(|| find("rust_begin_unwind"))
                        .expect("the panic")
                };
                let level = match how {
                    End::SupervisorPanic => 16 + self.expected().motor_irq,
                    _ => 0,
                };
                self.go_to_from(level, panic);
                assert_eq!(self.board.b.mcu.cpu.ipsr & 0x1ff, level);
                (
                    self.board.b.mcu.cpu.regs.r[0],
                    self.board.b.mcu.cpu.regs.r[1],
                    self.board.b.mcu.cpu.regs.r[2],
                ) = (at, 4, at + 8);
            }
            End::Hang => self.hang(),
            End::SectionStall => {
                self.hang();
                self.board.b.mcu.cpu.regs.basepri = 0x10;
            }
            End::Late | End::SupervisorStall => {
                let level = 16 + self.expected().motor_irq;
                let at = self.endless_loop();
                let back = self.go_to_from(level, at);
                assert_eq!(
                    self.board.b.mcu.cpu.ipsr & 0x1ff,
                    level,
                    "motor task did not run"
                );
                if how == End::SupervisorStall {
                    return stopped;
                }
                let resets = self.resets();
                for _ in 0..40 {
                    self.run(10);
                    stopped |= self.clock() == 0;
                }
                if self.resets() == resets {
                    self.board.b.mcu.cpu.regs.r[15] = back;
                }
            }
            End::NoStackLeft => {
                // Take the exception normally so its architectural state is real.
                // Then model a failed stack save without making the emulator write
                // an unmapped exception frame before executing the handler.
                {
                    let b = &mut self.board.b;
                    b.mcu.cpu.raise_sync(&b.mcu.sys, &mut b.mcu.mem, HARD_FAULT);
                    b.mcu.cpu.regs.r[13] = 0x1FFF_FFE0;
                    b.mcu.cpu.regs.msp = 0x1FFF_FFE0;
                };
            }
            End::MaskedHang => {
                self.hang();
                self.board.b.mcu.cpu.regs.primask = 1;
            }
        }
        stopped
    }
}
