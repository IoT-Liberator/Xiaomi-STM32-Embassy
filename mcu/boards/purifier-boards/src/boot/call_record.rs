//! The call entry must decide whether to return before using the loader's
//! stack, clocks or Rust runtime. Its first instruction sequence addresses
//! this word directly. The reservation is part of the called ABI. SRAM
//! history can use the adjacent words when the board selects that backend.
/// Record address, outside linker RAM.
pub const RECORD_ADDR: u32 = crate::flash_map::LAYOUT.retained.start;
/// Bytes reserved at the top of physical RAM.
pub const RECORD_RESERVED: u32 = crate::flash_map::LAYOUT.retained.len;
const _: () = assert!(RECORD_RESERVED >= 4 * core::mem::size_of::<u32>() as u32);
const _: () = assert!(RECORD_ADDR == crate::flash_map::RAM.end() - RECORD_RESERVED);

#[cfg(feature = "hal")]
pub(super) fn write_record(record: u32) {
    // SAFETY: the aligned first word is outside all linker sections.
    unsafe { (RECORD_ADDR as *mut u32).write_volatile(record) }
}

/// Read the retained attempt count after an exception.
#[cfg(feature = "hal")]
pub(super) fn read_record() -> u32 {
    // SAFETY: reserved physical RAM, excluded from all linker sections.
    unsafe { (RECORD_ADDR as *const u32).read_volatile() }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_record_is_outside_the_linked_ram() {
        assert_eq!(
            RECORD_ADDR,
            crate::flash_map::RAM.start + crate::flash_map::LINKED_RAM_LEN
        );
        assert!(crate::flash_map::RAM.contains(RECORD_ADDR, RECORD_RESERVED));
    }
}
