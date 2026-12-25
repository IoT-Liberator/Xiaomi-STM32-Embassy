//! The transfers of [`Master`], one register access after the other, with a time limit. The
//! drivers of the devices on the bus use it through `embedded-hal`.

use crate::{Error, Port, Reg};
use embedded_hal::i2c::{ErrorType, I2c, NoAcknowledgeSource, Operation};

mod recovery;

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
