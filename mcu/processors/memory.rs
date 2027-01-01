//! Byte ranges in the processor's address space. A bank is a single
//! contiguous span. Placement must never silently bridge gaps between banks.

/// Half-open address interval, in bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Region {
    /// Lowest byte address.
    pub start: u32,
    /// Byte count.
    pub len: u32,
}

impl Region {
    /// Construct a range with a representable exclusive upper address.
    pub const fn new(start: u32, len: u32) -> Self {
        assert!(
            start.checked_add(len).is_some(),
            "memory region address overflow"
        );
        Self { start, len }
    }

    /// Exclusive upper address.
    pub const fn end(self) -> u32 {
        self.start + self.len
    }

    /// Reserve bytes from the lowest addresses, leaving the rest in this region.
    pub const fn reserve_low(&mut self, len: u32) -> Self {
        assert!(len <= self.len, "low reservation exceeds available memory");
        let reserved = Self::new(self.start, len);
        *self = Self::new(reserved.end(), self.len - len);
        reserved
    }

    /// Reserve bytes from the highest addresses, leaving the rest in this region.
    pub const fn reserve_high(&mut self, len: u32) -> Self {
        assert!(len <= self.len, "high reservation exceeds available memory");
        self.len -= len;
        Self::new(self.end(), len)
    }

    /// Whether an entire range fits, including arithmetic overflow checks.
    pub const fn contains(self, start: u32, len: u32) -> bool {
        match (start.checked_add(len), self.start.checked_add(self.len)) {
            (Some(end), Some(limit)) => start >= self.start && end <= limit,
            _ => false,
        }
    }

    /// Whether two nonempty byte ranges share storage.
    pub const fn overlaps(self, other: Self) -> bool {
        self.len != 0 && other.len != 0 && self.start < other.end() && other.start < self.end()
    }
}

/// Contiguous memory selected by use. Multiple banks may have the same kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Bank {
    /// Internal program storage.
    Flash(Region),
    /// Read/write memory available to startup and the application.
    Sram(Region),
}

impl Bank {
    /// Check the entire requested extent against one flash bank.
    pub const fn contains_flash(banks: &[Self], region: Region) -> bool {
        let mut i = 0;
        while i < banks.len() {
            if let Self::Flash(bank) = banks[i]
                && bank.contains(region.start, region.len)
            {
                return true;
            }
            i += 1;
        }
        false
    }

    /// Select the SRAM bank whose base is specified by startup.
    pub const fn sram_at(banks: &[Self], base: u32) -> Region {
        let mut i = 0;
        while i < banks.len() {
            if let Self::Sram(bank) = banks[i]
                && bank.start == base
            {
                return bank;
            }
            i += 1;
        }
        panic!("startup SRAM base does not name a bank in the processor memory map")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reservations_consume_only_the_selected_bank() {
        let banks = [
            Bank::Sram(Region::new(0x8000, 0x40)),
            Bank::Sram(Region::new(0xb000, 0x80)),
        ];
        let mut available = Bank::sram_at(&banks, 0xb000);
        assert_eq!(available.reserve_low(12), Region::new(0xb000, 12));
        assert_eq!(available.reserve_high(8), Region::new(0xb078, 8));
        assert_eq!(available.reserve_low(0), Region::new(0xb00c, 0));
        assert_eq!(available.reserve_low(4), Region::new(0xb00c, 4));
        assert_eq!(available.reserve_high(16), Region::new(0xb068, 16));
        assert_eq!(available, Region::new(0xb010, 88));
    }

    #[test]
    #[should_panic(expected = "low reservation exceeds available memory")]
    fn low_reservation_cannot_cross_high_reservation() {
        let mut available = Region::new(0xb000, 64);
        available.reserve_high(32);
        available.reserve_low(33);
    }

    #[test]
    #[should_panic(expected = "high reservation exceeds available memory")]
    fn high_reservation_cannot_cross_low_reservation() {
        let mut available = Region::new(0xb000, 64);
        available.reserve_low(32);
        available.reserve_high(33);
    }

    #[test]
    fn disjoint_ranges_do_not_imply_more_usable_memory() {
        let banks = [
            Bank::Flash(Region::new(0x1000, 0x1000)),
            Bank::Flash(Region::new(0x3000, 0x1000)),
            Bank::Sram(Region::new(0x8000, 0x1000)),
            Bank::Sram(Region::new(0xb000, 0x1000)),
        ];
        assert!(Bank::contains_flash(&banks, Region::new(0x3000, 0x1000)));
        assert!(!Bank::contains_flash(&banks, Region::new(0x1000, 0x3000)));
        assert_eq!(Bank::sram_at(&banks, 0xb000), Region::new(0xb000, 0x1000));
        assert!(!Bank::sram_at(&banks, 0x8000).contains(u32::MAX, 2));
    }
}
