//! Blocking master for the I2C controller of STM32F1, STM32F4 and GD32F30x.
//!
//! Two things matter here beside the transfer itself:
//!
//! - **The end of a read** does not depend on how fast the software is. An acknowledge
//!   withdrawn too late lets the device send one byte more, and it can then hold SDA low.
//!   So the last bytes are taken while the controller stretches the clock.
//! - **A blocked bus** is freed. The device gets clocks by hand until it lets SDA go, then a
//!   STOP, and the controller is reset and set up again.
#![no_std]
#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use embedded_hal::i2c::{ErrorKind, ErrorType, I2c, NoAcknowledgeSource, Operation};

/// Registers of the controller, by their offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Reg {
    /// Control 1.
    Cr1 = 0x00,
    /// Control 2, the input clock in its low bits.
    Cr2 = 0x04,
    /// Data.
    Dr = 0x10,
    /// Status 1. Error flags are cleared by writing 0.
    Sr1 = 0x14,
    /// Status 2. Reading it after status 1 clears `ADDR`.
    Sr2 = 0x18,
    /// Clock control.
    Ccr = 0x1C,
    /// Rise time.
    Trise = 0x20,
}

/// One controller with its two pins.
pub trait Port {
    /// Read a register.
    fn read(&mut self, reg: Reg) -> u16;
    /// Write a register.
    fn write(&mut self, reg: Reg, value: u16);
    /// Time that never stops, in microseconds.
    fn now_us(&mut self) -> u64;
    /// Run a few register accesses without an interrupt in between.
    fn at_once<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R;
    /// Give the pins to [`Port::scl`] and [`Port::sda`], both high, or back to the
    /// controller.
    fn by_hand(&mut self, on: bool);
    /// Pull SCL low or let it go.
    fn scl(&mut self, high: bool);
    /// Pull SDA low or let it go.
    fn sda(&mut self, high: bool);
    /// The level of SDA.
    fn sda_high(&mut self) -> bool;
}

const PE: u16 = 1;
const START: u16 = 1 << 8;
const STOP: u16 = 1 << 9;
const ACK: u16 = 1 << 10;
const POS: u16 = 1 << 11;
const SWRST: u16 = 1 << 15;

const SB: u16 = 1;
const ADDR: u16 = 1 << 1;
const BTF: u16 = 1 << 2;
const RXNE: u16 = 1 << 6;
const TXE: u16 = 1 << 7;
const BERR: u16 = 1 << 8;
const ARLO: u16 = 1 << 9;
const AF: u16 = 1 << 10;
/// All error flags, cleared by 0.
const ERRORS: u16 = 0xDF00;

const BUSY: u16 = 1 << 1;

/// A STOP takes a few microseconds. Longer, and the bus is blocked.
const FREE_US: u64 = 200;
/// Half a clock by hand, 100 kHz.
const HALF_US: u64 = 5;
/// A device in the middle of a byte lets go after nine clocks at the latest.
const CLOCKS: u8 = 9;

/// Why a transfer failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No device has the address, or it did not take a byte.
    Nack(NoAcknowledgeSource),
    /// The bus was not free, also after a recovery.
    Blocked,
    /// The controller did not go on in time. It has been through a recovery.
    Timeout,
    /// SDA was not as sent.
    Arbitration,
}

impl embedded_hal::i2c::Error for Error {
    fn kind(&self) -> ErrorKind {
        match self {
            Self::Nack(source) => ErrorKind::NoAcknowledge(*source),
            Self::Blocked => ErrorKind::Bus,
            Self::Timeout => ErrorKind::Other,
            Self::Arbitration => ErrorKind::ArbitrationLoss,
        }
    }
}

/// The master of one bus.
pub struct Master<P> {
    port: P,
    /// Input clock, clock control and rise time.
    timing: [u16; 3],
    limit_us: u64,
    /// When the transfer under way has to be over.
    until_us: u64,
}

impl<P: Port> Master<P> {
    /// Take a controller that is set up for its bus clock. Its timing is kept for every
    /// later reset. A device that still holds SDA from before gets its clocks now.
    /// `limit_us`: for a whole transfer.
    pub fn new(mut port: P, limit_us: u64) -> Self {
        let timing = [
            port.read(Reg::Cr2) & 0x3F,
            port.read(Reg::Ccr),
            port.read(Reg::Trise),
        ];
        let mut master = Self {
            port,
            timing,
            limit_us,
            until_us: 0,
        };
        if !master.port.sda_high() {
            master.recover();
        }
        master
    }

    fn pause(&mut self, us: u64) {
        let from = self.port.now_us();
        while self.port.now_us().saturating_sub(from) < us {}
    }

    /// Free the bus and set the controller up again.
    fn recover(&mut self) {
        self.port.write(Reg::Cr1, 0);
        self.port.by_hand(true);
        self.pause(HALF_US);
        for _ in 0..CLOCKS {
            if self.port.sda_high() {
                break;
            }
            self.port.scl(false);
            self.pause(HALF_US);
            self.port.scl(true);
            self.pause(HALF_US);
        }
        // START, one bit and STOP: every device is at the beginning again. Both lines move
        // each time. The input filter of the F1 can keep a low level of either line that is
        // long gone, and only an edge on that line ends it, no reset (ES0340).
        self.port.sda(false);
        self.pause(HALF_US);
        self.port.scl(false);
        self.pause(HALF_US);
        self.port.scl(true);
        self.pause(HALF_US);
        self.port.sda(true);
        self.pause(HALF_US);
        self.port.by_hand(false);
        self.port.write(Reg::Cr1, SWRST);
        self.port.write(Reg::Cr1, 0);
        let [freq, ccr, trise] = self.timing;
        self.port.write(Reg::Cr2, freq);
        self.port.write(Reg::Ccr, ccr);
        self.port.write(Reg::Trise, trise);
        self.port.write(Reg::Cr1, PE);
    }

    /// Wait for one of the flags. A misplaced START or STOP seen on the way is only
    /// cleared: the chip reports them without a reason, and the transfer goes on.
    fn wait(&mut self, flag: u16, source: NoAcknowledgeSource) -> Result<(), Error> {
        loop {
            let sr1 = self.port.read(Reg::Sr1);
            if sr1 & ERRORS != 0 {
                self.port.write(Reg::Sr1, !(sr1 & ERRORS));
            }
            if sr1 & ARLO != 0 {
                return Err(Error::Arbitration);
            }
            if sr1 & AF != 0 {
                return Err(Error::Nack(source));
            }
            if sr1 & (ERRORS & !BERR) != 0 {
                return Err(Error::Timeout);
            }
            if sr1 & flag != 0 {
                return Ok(());
            }
            if self.port.now_us() > self.until_us {
                return Err(Error::Timeout);
            }
        }
    }

    /// The STOP before is through, and nobody holds the bus.
    fn free(&mut self) -> Result<(), Error> {
        let from = self.port.now_us();
        while self.port.read(Reg::Cr1) & STOP != 0 || self.port.read(Reg::Sr2) & BUSY != 0 {
            if self.port.now_us().saturating_sub(from) > FREE_US {
                return Err(Error::Blocked);
            }
        }
        Ok(())
    }

    /// START and address. `ADDR` is still set: the clock stands.
    fn address(&mut self, address: u8, read: bool) -> Result<(), Error> {
        self.port.write(Reg::Cr1, PE | ACK | START);
        self.wait(SB, NoAcknowledgeSource::Unknown)?;
        let byte = (address << 1) | u8::from(read);
        self.port.write(Reg::Dr, byte.into());
        self.wait(ADDR, NoAcknowledgeSource::Address)
    }

    fn send<'a>(&mut self, bytes: impl Iterator<Item = &'a u8>) -> Result<(), Error> {
        let _ = self.port.read(Reg::Sr2);
        // Gone only when the shift register is empty too.
        let mut gone = TXE;
        for byte in bytes {
            self.wait(TXE, NoAcknowledgeSource::Data)?;
            self.port.write(Reg::Dr, (*byte).into());
            gone = BTF;
        }
        self.wait(gone, NoAcknowledgeSource::Data)
    }

    fn take(&mut self) -> u8 {
        self.port.read(Reg::Dr).to_le_bytes()[0]
    }

    /// `count` bytes. `end` closes the read: STOP, or START for the next part. Nothing here
    /// is in a hurry, except the two accesses that go together.
    fn receive<'a>(
        &mut self,
        count: usize,
        mut into: impl Iterator<Item = &'a mut u8>,
        end: u16,
    ) -> Result<(), Error> {
        let data = NoAcknowledgeSource::Data;
        let mut put = |byte: u8| {
            if let Some(place) = into.next() {
                *place = byte;
            }
        };
        match count {
            1 => {
                // Refused before it begins. The device lets SDA go after it.
                self.port.write(Reg::Cr1, PE);
                let _ = self.port.read(Reg::Sr2);
                self.port.write(Reg::Cr1, PE | end);
                self.wait(RXNE, data)?;
                put(self.take());
            }
            2 => {
                // POS: the acknowledge bit is for the byte after the one coming in.
                self.port.write(Reg::Cr1, PE | ACK | POS);
                self.port.at_once(|port| {
                    let _ = port.read(Reg::Sr2);
                    port.write(Reg::Cr1, PE | POS);
                });
                self.wait(BTF, data)?;
                self.port.write(Reg::Cr1, PE | end);
                put(self.take());
                put(self.take());
            }
            _ => {
                let _ = self.port.read(Reg::Sr2);
                for _ in 3..count {
                    self.wait(RXNE, data)?;
                    put(self.take());
                }
                // Two bytes are here, the clock stands, the last one has not begun.
                self.wait(BTF, data)?;
                self.port.write(Reg::Cr1, PE);
                put(self.take());
                // The last one is here too, refused.
                self.wait(BTF, data)?;
                self.port.write(Reg::Cr1, PE | end);
                put(self.take());
                put(self.take());
            }
        }
        Ok(())
    }

    fn run(&mut self, address: u8, operations: &mut [Operation<'_>]) -> Result<(), Error> {
        self.free()?;
        self.until_us = self.port.now_us().saturating_add(self.limit_us);
        let mut rest = operations;
        loop {
            let read = match rest.first() {
                None => return Ok(()),
                Some(first) => matches!(first, Operation::Read(_)),
            };
            // Neighbours of one direction are one transfer.
            let same = rest
                .iter()
                .take_while(|op| matches!(op, Operation::Read(_)) == read)
                .count();
            let Some((now, later)) = rest.split_at_mut_checked(same) else {
                return Ok(());
            };
            let end = if later.is_empty() { STOP } else { 0 };
            self.address(address, read)?;
            if read {
                let count = now
                    .iter()
                    .map(|op| match op {
                        Operation::Read(bytes) => bytes.len(),
                        Operation::Write(_) => 0,
                    })
                    .fold(0, usize::saturating_add);
                let into = now.iter_mut().flat_map(|op| match op {
                    Operation::Read(bytes) => bytes.iter_mut(),
                    Operation::Write(_) => [].iter_mut(),
                });
                if count == 0 {
                    self.port.write(Reg::Cr1, PE);
                    let _ = self.port.read(Reg::Sr2);
                    self.port.write(Reg::Cr1, PE | end);
                } else {
                    self.receive(count, into, end)?;
                }
            } else {
                self.send(now.iter().flat_map(|op| match op {
                    Operation::Write(bytes) => bytes.iter(),
                    Operation::Read(_) => [].iter(),
                }))?;
                self.port.write(Reg::Cr1, PE | end);
            }
            rest = later;
        }
    }
}

impl<P> ErrorType for Master<P> {
    type Error = Error;
}

impl<P: Port> I2c for Master<P> {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        let mut result = self.run(address, operations);
        if result == Err(Error::Blocked) {
            // Nothing was sent yet: free the bus and begin again.
            self.recover();
            result = self.run(address, operations);
        }
        match result {
            // The device is not there or busy: the bus is fine.
            Err(Error::Nack(_)) => self.port.write(Reg::Cr1, PE | STOP),
            Err(Error::Blocked | Error::Timeout | Error::Arbitration) => self.recover(),
            Ok(()) => {}
        }
        result
    }
}

/// Defines `Wires`, the [`Port`] of a board: a controller of the PAC in `embassy_stm32` with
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
