//! Receiving end of XMODEM with CRC, in blocks of 128 bytes. It sorts the bytes. What
//! goes back to the sender, and when, is the caller's business.

/// Starts a block.
const SOH: u8 = 0x01;
/// The file is complete.
const EOT: u8 = 0x04;
/// Taken.
pub const ACK: u8 = 0x06;
/// Send it again.
pub const NAK: u8 = 0x15;
/// Give up. Two in a row, so that a disturbed byte does not end a transfer.
pub const CAN: u8 = 0x18;
/// Asks for the first block, with a CRC.
pub const START: u8 = b'C';
/// Bytes of the file in a block.
pub const DATA: usize = 128;
/// Start, number, its complement, data, CRC.
const BLOCK: usize = DATA + 5;

/// What a byte has brought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Received {
    /// Nothing yet.
    More,
    /// The next block, in [`Receiver::data`].
    Block,
    /// The block before, once more: the sender has missed the answer.
    Again,
    /// A disturbed block, or one that is not next.
    Bad,
    /// The end of the file.
    End,
    /// The sender gives up.
    Cancelled,
}

/// One transfer.
pub struct Receiver {
    block: [u8; BLOCK],
    len: usize,
    /// Number of the block that is next.
    next: u8,
    started: bool,
    cancels: u8,
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

impl Receiver {
    /// Before the first block.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            block: [0; BLOCK],
            len: 0,
            next: 1,
            started: false,
            cancels: 0,
        }
    }

    /// Data of the block that has just come.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        self.block.get(3..3 + DATA).unwrap_or_default()
    }

    /// The line has gone quiet: what there is of a block will not be completed.
    pub fn quiet(&mut self) {
        self.len = 0;
        self.cancels = 0;
    }

    /// Take a byte.
    pub fn byte(&mut self, byte: u8) -> Received {
        if self.len == 0 {
            let cancels = core::mem::take(&mut self.cancels);
            match byte {
                SOH => {}
                EOT => return Received::End,
                CAN if cancels > 0 => return Received::Cancelled,
                CAN => {
                    self.cancels = 1;
                    return Received::More;
                }
                _ => return Received::More,
            }
        }
        if let Some(place) = self.block.get_mut(self.len) {
            *place = byte;
        }
        self.len = self.len.saturating_add(1);
        if self.len < BLOCK {
            return Received::More;
        }
        self.len = 0;
        let [_, number, complement, .., high, low] = self.block;
        if number != !complement || crc(self.data()) != u16::from_be_bytes([high, low]) {
            return Received::Bad;
        }
        if number == self.next {
            self.next = self.next.wrapping_add(1);
            self.started = true;
            Received::Block
        } else if self.started && number == self.next.wrapping_sub(1) {
            Received::Again
        } else {
            Received::Bad
        }
    }
}

/// CRC-16 with the polynomial 0x1021 and start value 0.
#[must_use]
pub fn crc(data: &[u8]) -> u16 {
    data.iter().fold(0, |crc, byte| {
        (0..8).fold(crc ^ u16::from(*byte) << 8, |crc, _| {
            if crc & 0x8000 == 0 {
                crc << 1
            } else {
                crc << 1 ^ 0x1021
            }
        })
    })
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn block(number: u8, fill: u8) -> Vec<u8> {
        let mut b = std::vec![SOH, number, !number];
        b.extend([fill; DATA]);
        b.extend(crc(&[fill; DATA]).to_be_bytes());
        b
    }
    fn feed(r: &mut Receiver, bytes: &[u8]) -> Received {
        let got: Vec<Received> = bytes.iter().map(|b| r.byte(*b)).collect();
        let early = got.iter().rev().skip(1).filter(|g| **g != Received::More);
        assert_eq!(early.count(), 0, "{got:?}");
        got.last().copied().unwrap_or(Received::More)
    }

    #[test]
    fn blocks_in_order_are_taken_past_number_255_until_the_end() {
        assert_eq!(crc(b"123456789"), 0x31C3);
        let mut r = Receiver::new();
        for n in (0..=255).cycle().skip(1).take(600) {
            assert_eq!(feed(&mut r, &block(n, n ^ 0x5a)), Received::Block);
            assert_eq!(r.data(), [n ^ 0x5a; DATA]);
        }
        assert_eq!(r.byte(EOT), Received::End);
    }

    #[test]
    fn a_repeated_block_is_told_from_a_lost_one() {
        let mut r = Receiver::new();
        // Before the first block there is none to repeat.
        assert_eq!(feed(&mut r, &block(0, 1)), Received::Bad);
        assert_eq!(feed(&mut r, &block(1, 1)), Received::Block);
        assert_eq!(feed(&mut r, &block(1, 1)), Received::Again);
        assert_eq!(feed(&mut r, &block(3, 3)), Received::Bad);
        assert_eq!(feed(&mut r, &block(2, 2)), Received::Block);
    }

    #[test]
    fn a_disturbed_block_comes_again() {
        for at in 1..BLOCK {
            let mut r = Receiver::new();
            let flip = |(i, b)| if i == at { b ^ 0x10 } else { b };
            let b: Vec<u8> = block(1, 7).into_iter().enumerate().map(flip).collect();
            assert_eq!(feed(&mut r, &b), Received::Bad, "byte {at}");
            assert_eq!(feed(&mut r, &block(1, 7)), Received::Block);
        }
        // Half of one, and silence.
        let mut r = Receiver::new();
        let half: Vec<u8> = block(1, 7).into_iter().take(60).collect();
        assert_eq!(feed(&mut r, &half), Received::More);
        r.quiet();
        assert_eq!(feed(&mut r, &block(1, 7)), Received::Block);
    }

    #[test]
    fn only_two_cancels_in_a_row_end_it() {
        let mut r = Receiver::new();
        for b in [CAN, b'x', CAN] {
            assert_eq!(r.byte(b), Received::More);
        }
        assert_eq!(r.byte(CAN), Received::Cancelled);
        // A block of 1024 bytes is no block here.
        assert_eq!(r.byte(0x02), Received::More);
    }
}
