//! Reset-persistent boot attempt record of the 3H. The policy is shared, see
//! [`purifier_core::boot`].
pub use purifier_core::boot::*;
/// Record address, outside linker RAM.
pub const RECORD_ADDR: u32 = 0x2003_fff0;
/// Bytes reserved at the top of physical RAM.
pub const RECORD_RESERVED: u32 = 16;
const _: () = assert!(RECORD_ADDR == crate::flash_map::RAM.end() - RECORD_RESERVED);
/// Mark this boot healthy with one store.
#[cfg(target_os = "none")]
pub fn mark_healthy() {
    // SAFETY: reserved physical RAM, excluded from all linker sections.
    unsafe { (RECORD_ADDR as *mut u32).write_volatile(encode(0)) }
}
/// Read the record for telemetry.
#[cfg(target_os = "none")]
pub fn read() -> u32 {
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
