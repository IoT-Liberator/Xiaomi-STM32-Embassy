//! The [`Port`](crate::Port) of a board, as a macro that both board crates expand for the chips
//! of their HAL. This crate itself does not depend on it.

/// Defines `Wires`, the [`Port`](crate::Port) of a board: a controller of the PAC in `embassy_stm32` with
/// its two pins. `$by_hand` is `fn(Gpio, usize, bool)` and makes one pin an open-drain
/// output, or gives it back. That is the only thing the chip families do differently.
#[macro_export]
macro_rules! wires {
    ($by_hand:path) => {
        /// One controller, and its SCL and SDA as port and number.
        pub struct Wires {
            regs: embassy_stm32::pac::i2c::I2c,
            scl: (embassy_stm32::pac::gpio::Gpio, usize),
            sda: (embassy_stm32::pac::gpio::Gpio, usize),
            /// Keeps the clock and the pins.
            _set_up: embassy_stm32::i2c::I2c<
                'static,
                embassy_stm32::mode::Blocking,
                embassy_stm32::i2c::Master,
            >,
        }

        impl Wires {
            fn pull((port, pin): (embassy_stm32::pac::gpio::Gpio, usize), high: bool) {
                port.bsrr().write(|w| {
                    if high {
                        w.set_bs(pin, true);
                    } else {
                        w.set_br(pin, true);
                    }
                });
            }
        }

        impl $crate::Port for Wires {
            #[allow(clippy::cast_possible_truncation)]
            fn read(&mut self, reg: $crate::Reg) -> u16 {
                use $crate::Reg;
                let value = match reg {
                    Reg::Cr1 => self.regs.cr1().read().0,
                    Reg::Cr2 => self.regs.cr2().read().0,
                    Reg::Dr => self.regs.dr().read().0,
                    Reg::Sr1 => self.regs.sr1().read().0,
                    Reg::Sr2 => self.regs.sr2().read().0,
                    Reg::Ccr => self.regs.ccr().read().0,
                    Reg::Trise => self.regs.trise().read().0,
                };
                value as u16
            }
            fn write(&mut self, reg: $crate::Reg, value: u16) {
                use $crate::Reg;
                let value = value.into();
                match reg {
                    Reg::Cr1 => self.regs.cr1().write(|w| w.0 = value),
                    Reg::Cr2 => self.regs.cr2().write(|w| w.0 = value),
                    Reg::Dr => self.regs.dr().write(|w| w.0 = value),
                    Reg::Sr1 => self.regs.sr1().write(|w| w.0 = value),
                    Reg::Sr2 => {}
                    Reg::Ccr => self.regs.ccr().write(|w| w.0 = value),
                    Reg::Trise => self.regs.trise().write(|w| w.0 = value),
                }
            }
            fn now_us(&mut self) -> u64 {
                embassy_time::Instant::now().as_micros()
            }
            fn at_once<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
                cortex_m::interrupt::free(|_| f(self))
            }
            fn by_hand(&mut self, on: bool) {
                Self::pull(self.scl, true);
                Self::pull(self.sda, true);
                $by_hand(self.scl.0, self.scl.1, on);
                $by_hand(self.sda.0, self.sda.1, on);
            }
            fn scl(&mut self, high: bool) {
                Self::pull(self.scl, high);
            }
            fn sda(&mut self, high: bool) {
                Self::pull(self.sda, high);
            }
            fn sda_high(&mut self) -> bool {
                self.sda.0.idr().read().idr(self.sda.1) == embassy_stm32::pac::gpio::vals::Idr::HIGH
            }
        }
    };
}
